//! Repairs of real demos: `test-fixtures/ci_fixture.dem` damaged in memory
//! (runs in CI), and the four damaged Monday demos of #15 (`#[ignore]`d).

use super::*;
use dem::types::FrameData;

fn repair(bytes: &[u8]) -> Result<RepairOutcome, RepairError> {
    no_hooks(|hooks| repair_demo(bytes, hooks))
}

/// Every playback frame's (time, ordinal), in order.
fn playback_frames(bytes: &[u8]) -> Vec<(f32, i32)> {
    let demo = dem::open_demo_from_bytes(bytes).expect("parses");
    demo.directory
        .entries
        .iter()
        .skip(1)
        .flat_map(|e| e.frames.iter())
        .filter(|f| !matches!(f.frame_data, FrameData::NextSection))
        .map(|f| (f.time, f.frame))
        .collect()
}

/// The fixture with `len` bytes from `at` overwritten by rubble that no frame
/// header makes sense of (a type byte of 0xEE).
fn damaged_fixture(at: usize, len: usize) -> Vec<u8> {
    let mut bytes = crate::tests_fixture::fixture();
    bytes[at..at + len].fill(0xEE);
    bytes
}

#[test]
fn a_healthy_demo_is_not_damaged() {
    let outcome = repair(&crate::tests_fixture::fixture()).expect("repairs");
    assert_eq!(outcome, RepairOutcome::NotDamaged);
}

#[test]
fn a_demo_with_a_hole_is_repaired_and_keeps_the_frames_around_it() {
    let original = crate::tests_fixture::fixture();
    // Mid-file, well clear of the signon and the end: the fixture is ~10.9 MB.
    let (at, len) = (original.len() / 2, 300_000);
    let outcome = repair(&damaged_fixture(at, len)).expect("repairs");
    let RepairOutcome::Repaired { bytes, report } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_eq!(report.holes.len(), 1, "{report:?}");
    let hole = report.holes[0];
    assert!(hole.lost_secs > 0.0 && hole.lost_secs < 120.0, "{hole:?}");
    assert!(hole.bytes_skipped as usize >= len, "{hole:?}");
    assert_eq!(report.checks.parse_error, None);
    assert_eq!(report.checks.discarded_packets, 0);
    assert_eq!(report.checks.count_disagreements, 0);
    assert!(
        report
            .joins
            .iter()
            .all(|j| j.snapshot_placed && j.snapshot_entities > 0)
    );
    assert!(report.percent_kept() > 90.0 && report.percent_kept() < 100.0);

    // Every original frame before the hole and after it is still there, in
    // order; only the ramp's frames are new.
    let before: Vec<(f32, i32)> = playback_frames(&original)
        .into_iter()
        .filter(|(t, _)| *t <= hole.before_secs - 1.0 || *t >= hole.after_secs + 1.0)
        .collect();
    let repaired = playback_frames(&bytes);
    let mut it = repaired.iter();
    for frame in &before {
        assert!(it.any(|r| r == frame), "frame {frame:?} lost");
    }
}

/// The entity deltas of `bytes` that build on a packet the file doesn't have,
/// as [`crate::integrity`] finds them.
fn deltas_on_missing_packets(bytes: &[u8]) -> usize {
    use crate::integrity::{DeltaKind, check_delta_continuity};
    let demo = dem::open_demo_from_bytes(bytes).expect("parses");
    check_delta_continuity(&demo)
        .broken
        .iter()
        .filter(|b| b.kind == DeltaKind::PacketEntities)
        .count()
}

/// A hole of more than 3,000 packets: its ramp was capped there and skipped
/// packets the ones after them built on, so the engine decoded those from a
/// snapshot of long before. `viewdemo` stops at `m3_h1-1`'s third hole, which
/// is that long.
#[test]
fn a_long_hole_is_bridged_by_packets_that_build_on_ones_the_file_has() {
    let original = crate::tests_fixture::fixture();
    assert_eq!(deltas_on_missing_packets(&original), 0);
    let outcome = repair(&damaged_fixture(original.len() / 4, 4_000_000)).expect("repairs");
    let RepairOutcome::Repaired { bytes, report } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_eq!(report.joins.len(), 1, "{report:?}");
    assert!(report.joins[0].ramp_frames > 3_000, "{report:?}");
    assert_eq!(report.checks.discarded_packets, 0, "{report:?}");
    assert_eq!(deltas_on_missing_packets(&bytes), 0);
}

/// Where in the file the `incoming_sequence` of the first network frame at or
/// after `from` is: 436 bytes into its body, after the 9-byte frame header.
fn sequence_at_or_after(bytes: &[u8], from: usize) -> usize {
    let end = frame_walk::frames_end(bytes);
    let (starts, _) = frame_walk::frame_starts(bytes, frame_walk::DEMO_HEADER_SIZE, end);
    let frame = starts
        .into_iter()
        .find(|at| *at >= from && matches!(bytes[*at], 0 | 1));
    frame.expect("a network frame") + 9 + 436
}

/// One flipped bit in the packet number of a frame after a hole reads as a
/// jump of up to 2^21 packets or as a step back. Such a demo repairs, with no
/// packet the engine throws away and no jump in time at the hole.
#[test]
fn a_flipped_packet_number_after_a_hole_still_repairs() {
    let original = crate::tests_fixture::fixture();
    let (at, len) = (original.len() / 2, 300_000);
    for (past, bit) in [(200_000, 21), (200_000, 14), (0, 21), (0, 12)] {
        let mut bytes = damaged_fixture(at, len);
        let sequence = sequence_at_or_after(&original, at + len + past);
        bytes[sequence + bit / 8] ^= 1 << (bit % 8);
        let outcome = repair(&bytes).unwrap_or_else(|e| panic!("bit {bit}: {e}"));
        let RepairOutcome::Repaired { bytes, report } = outcome else {
            panic!("bit {bit}, {past} on: {outcome:?}");
        };
        assert_eq!(report.checks.discarded_packets, 0, "bit {bit}: {report:?}");
        let longest_step = server_clock(&bytes)
            .windows(2)
            .map(|w| w[1].0 - w[0].0)
            .fold(0.0f32, f32::max);
        assert!(longest_step < 1.0, "bit {bit}, {past} on: {longest_step} s");
    }
}

/// Each network frame's `svc_time` (the server clock), in order.
fn server_clock(bytes: &[u8]) -> Vec<(f32, f32)> {
    use dem::types::{EngineMessage, MessageData, NetMessage};
    let demo = dem::open_demo_from_bytes(bytes).expect("parses");
    demo.directory
        .entries
        .iter()
        .skip(1)
        .flat_map(|e| e.frames.iter())
        .filter_map(|f| match &f.frame_data {
            FrameData::NetworkMessage(n) => match &n.1.messages {
                MessageData::Parsed(msgs) => msgs.iter().find_map(|m| match m {
                    NetMessage::EngineMessage(em) => match &**em {
                        EngineMessage::SvcTime(t) => Some((f.time, t.time)),
                        _ => None,
                    },
                    _ => None,
                }),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// `viewdemo` plays the world by the server clock (`svc_time`), which runs
/// ahead of the frame time by however long the server had been up when the
/// recording started (about 300 s in the fixture, 10.6 s in `m1_h2`). The
/// join's ramp frames were stamped with frame times, taking the clock back
/// that far at every hole, and `viewdemo` left the map (#15).
#[test]
fn a_repair_keeps_the_server_clock_rising_through_each_join() {
    let original = crate::tests_fixture::fixture();
    let (at, len) = (original.len() / 2, 300_000);
    let outcome = repair(&damaged_fixture(at, len)).expect("repairs");
    let original = server_clock(&original);
    let RepairOutcome::Repaired { bytes, report } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_eq!(report.joins.len(), 1, "{report:?}");
    // How far the original's clock ever steps back between two frames.
    let worst_step = |clock: &[(f32, f32)]| {
        clock
            .windows(2)
            .map(|w| w[1].1 - w[0].1)
            .fold(0.0f32, f32::min)
    };
    let repaired = server_clock(&bytes);
    assert!(
        worst_step(&repaired) >= worst_step(&original) - 0.1,
        "the server clock steps back {} s in the repair, {} s in the original",
        -worst_step(&repaired),
        -worst_step(&original)
    );
}

/// The frame right before a hole carries a time far ahead of the recording
/// around it (a bit flip in its header, as at `m1_h2`'s third hole): the
/// search for where the recording resumes must not wait for that time, or it
/// never finds the resume and everything after the hole is lost.
#[test]
fn a_damaged_time_right_before_a_hole_does_not_hide_the_resume() {
    let original = crate::tests_fixture::fixture();
    let mut bytes = damaged_fixture(original.len() / 2, 300_000);
    let end = frame_walk::frames_end(&bytes);
    let (starts, _) = frame_walk::frame_starts(&bytes, frame_walk::DEMO_HEADER_SIZE, end);
    let last = *starts.last().expect("frames before the hole");
    bytes[last + 1..last + 5].copy_from_slice(&50_000f32.to_le_bytes());
    let outcome = repair(&bytes).expect("repairs");
    let RepairOutcome::Repaired { report, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert!(!report.ends_at_last_hole, "{report:?}");
    assert_eq!(report.holes.len(), 1, "{report:?}");
    // The hole is the 300 KB of rubble and the frame it cut through, as
    // without the damaged time: the recording resumes right after it.
    let hole = report.holes[0];
    assert!(hole.bytes_skipped < 310_000, "{hole:?}");
    assert!(hole.lost_secs < 10.0, "{hole:?}");
}

/// Every playback frame whose view (origin, angles, health) is out of range:
/// (time, what).
fn views_out_of_range(bytes: &[u8]) -> Vec<(f32, &'static str)> {
    let demo = dem::open_demo_from_bytes(bytes).expect("parses");
    demo.directory
        .entries
        .iter()
        .skip(1)
        .flat_map(|e| e.frames.iter())
        .filter_map(|f| match &f.frame_data {
            FrameData::NetworkMessage(n) if !view_range::info_in_range(&n.1.info) => {
                Some((f.time, "network"))
            }
            FrameData::ClientData(c) if !view_range::client_data_in_range(c) => {
                Some((f.time, "client data"))
            }
            _ => None,
        })
        .collect()
}

/// Damage that reaches the bodies of the first frames after a hole, headers
/// intact, as in `m3_h2`: the first network frame after it holds a view
/// origin of 6.3e10, a yaw of 1.1e12 and a health of -2147483548, and a
/// client-data frame a yaw of 4.9e21. Every ramp frame copied that view, and
/// the screen was black for the whole cut (#15).
#[test]
fn a_damaged_view_at_the_edge_of_a_hole_reaches_no_written_frame() {
    // Offsets into a frame's body: a network frame's `demo_info` opens with
    // its timestamp, then `ref_params` (view origin at 0, client view angles
    // at 128, health at 140); a client-data frame's origin, then its angles.
    const VIEW_ORIGIN_Y: usize = 4 + 4;
    const CLIENT_YAW: usize = 4 + 128 + 4;
    const HEALTH: usize = 4 + 140;
    const CLIENT_DATA_YAW: usize = 12 + 4;
    const BODY: usize = 9;
    let original = crate::tests_fixture::fixture();
    let mut bytes = damaged_fixture(original.len() / 2, 300_000);
    let bridged = bridge::bridge(
        &bytes,
        bridge::BridgeHooks {
            progress: &mut |_| {},
            is_cancelled: &|| false,
        },
    )
    .expect("bridges");
    let resume = bridged.cuts[0].resume;
    let end = frame_walk::frames_end(&bytes);
    let (starts, _) = frame_walk::frame_starts(&bytes, resume, end);
    let mut network_damaged = 0;
    let mut client_data_damaged = 0;
    for &at in starts.iter().take(16) {
        let body = at + BODY;
        match bytes[at] {
            0 | 1 if network_damaged < 2 => {
                bytes[body + VIEW_ORIGIN_Y..][..4].copy_from_slice(&6.3e10f32.to_le_bytes());
                bytes[body + CLIENT_YAW..][..4].copy_from_slice(&1.1e12f32.to_le_bytes());
                bytes[body + HEALTH..][..4].copy_from_slice(&(-2_147_483_548i32).to_le_bytes());
                network_damaged += 1;
            }
            4 if client_data_damaged < 1 => {
                bytes[body + CLIENT_DATA_YAW..][..4].copy_from_slice(&4.9e21f32.to_le_bytes());
                client_data_damaged += 1;
            }
            _ => {}
        }
    }
    assert_eq!((network_damaged, client_data_damaged), (2, 1));
    let outcome = repair(&bytes).expect("repairs");
    let RepairOutcome::Repaired { bytes, report } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_eq!(report.holes.len(), 1, "{report:?}");
    assert!(report.joins[0].ramp_frames > 0, "{report:?}");
    assert!(
        report.views_restated > report.joins[0].ramp_frames,
        "{report:?}"
    );
    let bad = views_out_of_range(&bytes);
    assert!(
        bad.is_empty(),
        "{} frames carry a view out of range, first {:?}",
        bad.len(),
        bad.first()
    );
}

/// Damage that runs to the end of the file: nothing resumes after it, so the
/// repair is the recording up to the break, with no gap to list.
#[test]
fn a_demo_damaged_to_its_end_is_repaired_up_to_the_break() {
    let original = crate::tests_fixture::fixture();
    let len = 200_000;
    let outcome = repair(&damaged_fixture(original.len() - len, len)).expect("repairs");
    let RepairOutcome::Repaired { bytes, report } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert!(report.ends_at_last_hole, "{report:?}");
    assert!(report.holes.is_empty(), "{report:?}");
    assert!(report.percent_kept() > 97.0, "{report:?}");
    assert_eq!(find_first_hole(&bytes), None);
}

/// A hole, a resume point after it that reads, and then damage inside a
/// frame too far from the end for the trim to reach: the stretch after the
/// hole never parses whole, so it is left out and the repair is the recording
/// up to the hole. It says so, rather than reporting a repair that lost
/// nothing.
#[test]
fn a_stretch_after_the_last_hole_that_never_parses_is_reported_as_lost() {
    let original = crate::tests_fixture::fixture();
    // Two thirds of the fixture: past the frames a resume point is checked
    // on, and more than `MAX_TRIM_FRAMES` frames before the end.
    let mut bytes = message_damaged_fixture_at(2, 3);
    let at = original.len() / 4;
    bytes[at..at + 100_000].fill(0xEE);
    let outcome = repair(&bytes).expect("repairs");
    let RepairOutcome::Repaired { report, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert!(report.percent_kept() < 30.0, "{report:?}");
    assert!(report.ends_at_last_hole, "{report:?}");
}

/// As above with the damaged frame near the end: the stretch after the hole is
/// kept up to that frame, the frames from there on are trimmed off, and the
/// repair says it ends early.
#[test]
fn a_last_stretch_trimmed_before_the_end_is_reported_as_ending_there() {
    let original = crate::tests_fixture::fixture();
    let mut bytes = message_damaged_fixture_at(199, 200);
    let at = original.len() / 4;
    bytes[at..at + 100_000].fill(0xEE);
    let outcome = repair(&bytes).expect("repairs");
    let RepairOutcome::Repaired { report, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_eq!(report.holes.len(), 1, "{report:?}");
    assert!(report.percent_kept() < 99.0, "{report:?}");
    assert!(report.ends_at_last_hole, "{report:?}");
}

/// Damage right where playback starts, behind an intact signon. The signon's
/// last frames sit next to the hole, and their times spread over the map's
/// loading (17 to 22.7 s in the fixture): judged as edge frames, three were
/// dropped, the first directory entry no longer ended where it said, and the
/// result did not parse.
#[test]
fn a_demo_damaged_where_playback_starts_keeps_its_signon_whole() {
    let original = crate::tests_fixture::fixture();
    let e0 = frame_walk::entry0_end(&original, frame_walk::frames_end(&original)).expect("signon");
    let outcome = repair(&damaged_fixture(e0, 300_000)).expect("repairs");
    let RepairOutcome::Repaired { report, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_eq!(report.holes.len(), 1, "{report:?}");
    assert_eq!(report.checks.parse_error, None);
}

#[test]
fn a_repair_can_be_cancelled() {
    let original = crate::tests_fixture::fixture();
    let bytes = damaged_fixture(original.len() / 2, 300_000);
    let result = repair_demo(
        &bytes,
        RepairHooks {
            progress: &mut |_| {},
            is_cancelled: &|| true,
        },
    );
    assert_eq!(result, Err(RepairError::Cancelled));
}

#[test]
fn progress_runs_through_every_step_and_never_goes_back() {
    let original = crate::tests_fixture::fixture();
    let bytes = damaged_fixture(original.len() / 2, 300_000);
    let mut seen: Vec<RepairProgress> = Vec::new();
    let outcome = repair_demo(
        &bytes,
        RepairHooks {
            progress: &mut |p| seen.push(p),
            is_cancelled: &|| false,
        },
    );
    assert!(matches!(outcome, Ok(RepairOutcome::Repaired { .. })));
    assert!(seen.windows(2).all(|w| w[1].fraction >= w[0].fraction));
    for step in [
        RepairStep::FindingHoles,
        RepairStep::Reading,
        RepairStep::RebuildingJoins,
        RepairStep::Writing,
        RepairStep::Checking,
    ] {
        assert!(seen.iter().any(|p| p.step == step), "{step:?} never shown");
    }
    assert_eq!(seen.last().map(|p| p.fraction), Some(1.0));
}

#[test]
fn a_file_that_is_not_a_demo_cannot_be_repaired() {
    assert_eq!(repair(&[0xEE; 4096]), Err(RepairError::NoSignon));
}

/// The four damaged Monday demos of #15 (`monday-wsod25_r07_*.dem`), from
/// `DOD_REPAIR_DEMOS` (a folder), else the PRE install's `dod` folder: each
/// repairs with its holes found and every check passed. `m1_h2`'s third hole
/// comes after a level change (`dod_anzio` to `dod_pandemic_aim`).
/// `cargo test -p analysis --release -- --ignored --nocapture monday_demos`.
#[test]
#[ignore = "needs the four damaged Monday demos of #15: DOD_REPAIR_DEMOS or the PRE install's dod folder"]
fn the_monday_demos_repair_with_their_holes_found() {
    let folder = std::env::var_os("DOD_REPAIR_DEMOS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod",
            )
        });
    // (demo, holes, hole times before/after in recording seconds)
    let expected: [(&str, &[(f32, f32)]); 4] = [
        ("m1_h1", &[(39.2, 68.6), (816.3, 828.8)]),
        (
            "m1_h2",
            &[(718.9, 740.2), (1109.6, 1116.0), (1504.3, 1519.2)],
        ),
        ("m3_h1-1", &[(70.5, 100.1), (459.9, 472.5), (849.1, 893.3)]),
        ("m3_h2", &[(636.7, 658.6)]),
    ];
    for (name, holes) in expected {
        let path = folder.join(format!("monday-wsod25_r07_{name}.dem"));
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("{}: {e} (set DOD_REPAIR_DEMOS)", path.display()));
        let outcome = repair(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let RepairOutcome::Repaired { report, .. } = outcome else {
            panic!("{name}: not repaired: {outcome:?}");
        };
        println!(
            "{name}: {} holes, {:.0} s lost, {:.1}% kept, {} frames, joins {:?}",
            report.holes.len(),
            report.seconds_lost(),
            report.percent_kept(),
            report.checks.frames,
            report.joins
        );
        assert_eq!(
            report.holes.len(),
            holes.len(),
            "{name}: {:?}",
            report.holes
        );
        for (hole, (before, after)) in report.holes.iter().zip(holes) {
            assert!((hole.before_secs - before).abs() < 0.5, "{name}: {hole:?}");
            assert!((hole.after_secs - after).abs() < 0.5, "{name}: {hole:?}");
        }
        assert_eq!(
            report.joins.len(),
            holes.len(),
            "{name}: {:?}",
            report.joins
        );
    }
}

#[test]
fn the_first_hole_is_found_where_the_frames_stop_reading() {
    let original = crate::tests_fixture::fixture();
    assert_eq!(find_first_hole(&original), None);
    let at = original.len() / 2;
    let hole = find_first_hole(&damaged_fixture(at, 300_000)).expect("a hole");
    assert!(
        hole.byte_offset as usize <= at && hole.byte_offset as usize > at - 70_000,
        "{hole:?}"
    );
    assert!(hole.after_secs > 60.0, "{hole:?}");
}

/// The fixture cut off `extra` bytes into the network frame that starts about
/// two thirds through it, as an interrupted copy leaves a file (#1983): every
/// frame before that one whole, the directory gone with the end of the file.
/// Returns the cut file and the frames before the cut.
fn cut_fixture(extra: usize) -> (Vec<u8>, usize) {
    let whole = crate::tests_fixture::fixture();
    let end = frame_walk::frames_end(&whole);
    let (starts, _) = frame_walk::frame_starts(&whole, frame_walk::DEMO_HEADER_SIZE, end);
    let k = (starts.len() * 2 / 3..starts.len())
        .find(|&k| whole[starts[k]] == 1 && starts[k + 1] - starts[k] > extra + 9)
        .expect("a network frame");
    (whole[..starts[k] + extra].to_vec(), k)
}

/// A file cut off with 64 bytes or fewer after its last whole frame
/// (`END_SLACK_BYTES`), or right on a frame's edge: its frames walk to the
/// end, but it has no directory, so `playdemo` refuses it. It is a hole
/// all the same, and the repair writes a directory after the last whole frame
/// that every frame before the cut is played from.
#[test]
fn a_demo_cut_off_at_any_point_has_a_hole_and_repairs_to_its_last_whole_frame() {
    for extra in [0, 20, 64] {
        let (cut, frames_before) = cut_fixture(extra);
        assert!(lost_directory(&cut));
        let hole = find_first_hole(&cut).unwrap_or_else(|| panic!("+{extra}: no hole"));
        assert!(hole.no_directory, "+{extra}: {hole:?}");
        assert_eq!(hole.bytes_unread, extra as u64, "+{extra}: {hole:?}");
        let outcome = repair(&cut).expect("repairs");
        let RepairOutcome::Repaired { bytes, report } = outcome else {
            panic!("+{extra}: not repaired: {outcome:?}");
        };
        assert!(report.holes.is_empty(), "+{extra}: {report:?}");
        assert!(report.ends_at_last_hole, "+{extra}: {report:?}");
        assert!(
            report.seconds_lost().is_sign_positive(),
            "+{extra}: -0 s lost"
        );
        assert!(!lost_directory(&bytes), "+{extra}");
        assert_eq!(find_first_hole(&bytes), None, "+{extra}");
        // Every frame before the cut is in the repair: the signon's, the
        // playback's, and the closing frame the repair adds.
        let parsed: usize = dem::open_demo_from_bytes(&bytes)
            .expect("parses")
            .directory
            .entries
            .iter()
            .map(|e| e.frames.len())
            .sum();
        assert!(
            parsed >= frames_before,
            "+{extra}: {parsed} of {frames_before}"
        );
    }
}

/// A file cut off further into a frame already had a hole; it is told apart
/// from a gap by its missing directory.
#[test]
fn a_demo_cut_off_well_into_a_frame_says_it_has_no_directory() {
    let (cut, _) = cut_fixture(300);
    let hole = find_first_hole(&cut).expect("a hole");
    assert!(hole.no_directory, "{hole:?}");
    let original = crate::tests_fixture::fixture();
    let gap = find_first_hole(&damaged_fixture(original.len() / 2, 300_000)).expect("a hole");
    assert!(!gap.no_directory, "{gap:?}");
    assert!(hole.cut_at_hole && !gap.cut_at_hole, "{hole:?} {gap:?}");
}

/// A file with a gap that was also cut off (a damaged recording copied by an
/// interrupted copy) has no directory, but its first hole is the gap, not the
/// cut: its repair cuts the gap out and brings back what follows it, so it is
/// not told apart as only cut off (#1983).
#[test]
fn a_gap_in_a_file_that_also_lost_its_directory_is_not_the_cut() {
    let original = crate::tests_fixture::fixture();
    let damaged = damaged_fixture(original.len() / 3, 300_000);
    let headless = &damaged[..frame_walk::frames_end(&damaged) - 5000];
    assert!(lost_directory(headless));
    let hole = find_first_hole(headless).expect("a hole");
    assert!(hole.no_directory, "{hole:?}");
    assert!(!hole.cut_at_hole, "{hole:?}");
    for extra in [0, 20, 64, 300] {
        let (cut, _) = cut_fixture(extra);
        let hole = find_first_hole(&cut).expect("a hole");
        assert!(hole.cut_at_hole, "+{extra}: {hole:?}");
    }
}

/// An HLTV proxy stamps its first frames a little below zero. Cut off right
/// on a frame's edge, such a demo is a hole with no directory all the same,
/// and since #2058 its start reads, so it repairs to its last whole frame
/// (`a_cut_off_demo_whose_first_frames_are_stamped_below_zero_repairs` covers
/// a cut part-way into a frame).
#[test]
fn a_demo_stamped_below_zero_and_cut_on_a_frame_edge_repairs() {
    let (mut cut, _) = cut_fixture(0);
    cut[frame_walk::DEMO_HEADER_SIZE + 1..frame_walk::DEMO_HEADER_SIZE + 5]
        .copy_from_slice(&(-0.0128f32).to_le_bytes());
    let hole = find_first_hole(&cut).expect("a hole");
    assert!(hole.no_directory, "{hole:?}");
    let outcome = repair(&cut).expect("repairs");
    let RepairOutcome::Repaired { bytes, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert!(!lost_directory(&bytes));
    assert_eq!(find_first_hole(&bytes), None);
}

/// Every demo in `DOD_ANALYSIS_DEMOS` (or the PRE install's `dod` folder)
/// with only its directory taken away, as a copy cut off right at the end
/// leaves it: each is a hole with no directory, and a repair either writes a
/// demo whose directory reads or fails with an error, never a demo that
/// still has no directory. Prints how many repaired; the failures are
/// #2008's.
#[test]
#[ignore = "needs a folder of demos (DOD_ANALYSIS_DEMOS or the PRE install)"]
fn every_demo_without_its_directory_repairs_or_says_why_not() {
    let folder = std::env::var_os("DOD_ANALYSIS_DEMOS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(concat!(
                r"C:\Program Files (x86)\Steam\steamapps\common",
                r"\Half-Life - PRE-Anniversary for Movies\dod"
            ))
        });
    let demos: Vec<_> = std::fs::read_dir(&folder)
        .unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dem")))
        .take(40)
        .collect();
    assert!(!demos.is_empty(), "no demo in {}", folder.display());
    let (mut repaired, mut failed) = (0, Vec::new());
    for path in &demos {
        let Ok(whole) = std::fs::read(path) else {
            continue;
        };
        if lost_directory(&whole) {
            continue;
        }
        let cut = &whole[..frame_walk::frames_end(&whole)];
        assert!(lost_directory(cut), "{}", path.display());
        match repair(cut) {
            Ok(RepairOutcome::Repaired { bytes, .. }) => {
                assert!(!lost_directory(&bytes), "{}", path.display());
                repaired += 1;
            }
            Ok(RepairOutcome::NotDamaged) => panic!("{}: not damaged", path.display()),
            Ok(RepairOutcome::Refused { reasons, .. }) => {
                failed.push(format!("{}: refused {reasons:?}", path.display()));
            }
            Err(err) => failed.push(format!("{}: {err}", path.display())),
        }
    }
    eprintln!("{repaired} repaired, {} failed:", failed.len());
    for line in &failed {
        eprintln!("  {line}");
    }
}

/// A file shorter than a demo header: no frame starts inside it, and nothing
/// is past its end to count as unread.
#[test]
fn a_file_shorter_than_a_demo_header_has_no_hole() {
    let mut bytes = b"HLDEMO\0\0".to_vec();
    bytes.resize(300, 0);
    assert_eq!(find_first_hole(&bytes), None);
}

/// The fixture with one mid-file network frame's messages overwritten, its
/// frame header (and so its length) left intact.
fn message_damaged_fixture() -> Vec<u8> {
    message_damaged_fixture_at(1, 2)
}

/// [`message_damaged_fixture`] with the damaged frame `numerator /
/// denominator` of the way through the network frames.
fn message_damaged_fixture_at(numerator: usize, denominator: usize) -> Vec<u8> {
    let mut bytes = crate::tests_fixture::fixture();
    let demo = dem::open_demo_from_bytes(&bytes).expect("parses");
    let spans: Vec<_> = demo
        .directory
        .entries
        .iter()
        .flat_map(|e| &e.frames)
        .filter_map(|f| match &f.frame_data {
            FrameData::NetworkMessage(n) => n.1.source_span.clone(),
            _ => None,
        })
        .filter(|span| span.len() > 64)
        .collect();
    let span = spans[spans.len() * numerator / denominator].clone();
    bytes[span].fill(0xEE);
    bytes
}

/// Damage inside a frame whose header reads: the analyzer's tolerant parse
/// stops there and flags the demo (#811), but the frames walk to the end, so
/// the repair has no hole to cut out. Studio asks `find_first_hole` before
/// it offers Repair, and leaves Split alone for such a demo.
#[test]
fn damage_inside_a_frame_is_no_hole_and_nothing_to_repair() {
    let bytes = message_damaged_fixture();
    let analysis = crate::Analysis::try_from_bytes(&bytes).expect("the frames before it read");
    assert!(analysis.demo_info.damage.is_some(), "the analyzer flags it");
    assert_eq!(find_first_hole(&bytes), None);
    assert_eq!(repair(&bytes).expect("repairs"), RepairOutcome::NotDamaged);
}

/// The fixture with the first frame of its signon and the first of its
/// playback stamped a little below zero, as an HLTV proxy stamps them.
fn fixture_starting_below_zero() -> Vec<u8> {
    let mut bytes = crate::tests_fixture::fixture();
    let e0 = frame_walk::entry0_end(&bytes, frame_walk::frames_end(&bytes)).expect("signon");
    for (at, time) in [(frame_walk::DEMO_HEADER_SIZE, -0.0128f32), (e0, -0.0021)] {
        bytes[at + 1..at + 5].copy_from_slice(&time.to_le_bytes());
    }
    bytes
}

/// A healthy HLTV demo whose first frames are stamped a little below zero
/// read as damaged at its first byte, so the Demo Auditor listed it (#2058).
#[test]
fn a_demo_whose_first_frames_are_stamped_below_zero_is_not_damaged() {
    let bytes = fixture_starting_below_zero();
    assert_eq!(find_first_hole(&bytes), None);
    assert_eq!(repair(&bytes).expect("repairs"), RepairOutcome::NotDamaged);
}

/// Such a demo cut off part-way through a network frame repairs to its last
/// whole frame; before #2058 its signon did not read (`NoSignon`).
#[test]
fn a_cut_off_demo_whose_first_frames_are_stamped_below_zero_repairs() {
    let whole = fixture_starting_below_zero();
    let end = frame_walk::frames_end(&whole);
    let (starts, _) = frame_walk::frame_starts(&whole, frame_walk::DEMO_HEADER_SIZE, end);
    // A network frame past two thirds, cut 100 bytes in: more than
    // `END_SLACK_BYTES` left after the last whole frame.
    let at = *starts
        .iter()
        .find(|&&s| s > whole.len() * 2 / 3 && matches!(whole[s], 0 | 1))
        .expect("a network frame past two thirds");
    let cut = &whole[..at + 100];
    assert!(find_first_hole(cut).is_some());
    let outcome = repair(cut).expect("repairs");
    let RepairOutcome::Repaired { bytes, report } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert!(report.ends_at_last_hole, "{report:?}");
    assert_eq!(report.checks.parse_error, None);
    assert_eq!(find_first_hole(&bytes), None);
    assert!(playback_frames(&bytes).first().is_some_and(|f| f.0 < 0.0));
}

/// The wider floor lets frames stamped a little below zero through the walk,
/// so a damaged stretch stamped -0.5 s right where the recording resumes
/// must not be where the repair resumes: the search never resumes before the
/// time the recording had reached ahead of the hole (#2058).
#[test]
fn a_resume_point_is_never_taken_at_a_negative_time() {
    const STAMPED: usize = 8;
    let original = crate::tests_fixture::fixture();
    let mut bytes = damaged_fixture(original.len() / 2, 300_000);
    let cuts_of = |bytes: &[u8]| {
        bridge::bridge(
            bytes,
            bridge::BridgeHooks {
                progress: &mut |_| {},
                is_cancelled: &|| false,
            },
        )
        .expect("bridges")
        .cuts
    };
    let resume = cuts_of(&bytes)[0].resume;
    let end = frame_walk::frames_end(&bytes);
    let (starts, _) = frame_walk::frame_starts(&bytes, resume, end);
    for &at in &starts[..STAMPED] {
        bytes[at + 1..at + 5].copy_from_slice(&(-0.5f32).to_le_bytes());
    }
    let cuts = cuts_of(&bytes);
    assert_eq!(cuts.len(), 1, "{cuts:?}");
    assert!(cuts[0].resume >= starts[STAMPED], "{cuts:?}");
    let outcome = repair(&bytes).expect("repairs");
    let RepairOutcome::Repaired { bytes, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_eq!(find_first_hole(&bytes), None);
}

#[test]
fn a_repair_with_no_holes_loses_zero_seconds_not_minus_zero() {
    let report = RepairReport {
        ends_at_last_hole: true,
        ..RepairReport::default()
    };
    assert!(report.seconds_lost().is_sign_positive());
    assert_eq!(format!("{:.0}", report.seconds_lost()), "0");
}
