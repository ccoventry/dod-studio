//! Repairs of real demos: `test-fixtures/ci_fixture.dem` damaged in memory
//! (runs in CI), and the four damaged Monday demos of #15 (`#[ignore]`d).

use super::*;
use dem::types::FrameData;

pub(super) fn repair(bytes: &[u8]) -> Result<RepairOutcome, RepairError> {
    no_hooks(|hooks| repair_demo(bytes, hooks))
}

/// Every playback frame's (time, ordinal), in order.
pub(super) fn playback_frames(bytes: &[u8]) -> Vec<(f32, i32)> {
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

/// A copy that stopped after Windows gave the file its full size: zeros from
/// two thirds in to the end, the directory among them. The zeros read as
/// frames (type 0, 0 s, empty) to the end of the file, so the repair found
/// nothing to cut, or with a cut-off check refused the result (#2059). It
/// ends at the last whole frame before the zeros.
#[test]
fn a_copy_cut_off_at_full_size_repairs_to_its_last_whole_frame() {
    let whole = crate::tests_fixture::fixture();
    let keep = whole.len() * 2 / 3;
    let mut padded = whole[..keep].to_vec();
    padded.resize(whole.len(), 0);
    // The frames that end before the cut.
    let (before, _) = frame_walk::frame_starts(&whole, frame_walk::DEMO_HEADER_SIZE, keep);
    // The frame the copy stopped in keeps its header, so the walk can take
    // it, and stops at the zeros after it at the latest.
    let (all, _) = frame_walk::frame_starts(
        &whole,
        frame_walk::DEMO_HEADER_SIZE,
        frame_walk::frames_end(&whole),
    );
    let after_cut = all[before.len() + 1];
    let hole = find_first_hole(&padded).expect("a hole");
    assert!(hole.byte_offset as usize <= after_cut, "{hole:?}");
    let outcome = repair(&padded).expect("repairs");
    let RepairOutcome::Repaired { bytes, report } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert!(report.ends_at_last_hole, "{report:?}");
    assert!(report.holes.is_empty(), "{report:?}");
    assert_eq!(report.checks.parse_error, None);
    assert_eq!(find_first_hole(&bytes), None);
    // The frames before the cut and no zeros: a few may be trimmed off the
    // end for not parsing, and the repair adds the closing section end.
    let end = frame_walk::frames_end(&bytes);
    let (kept, _) = frame_walk::frame_starts(&bytes, frame_walk::DEMO_HEADER_SIZE, end);
    assert!(
        kept.len() + 64 >= before.len() && kept.len() <= before.len() + 1,
        "{} of {}",
        kept.len(),
        before.len()
    );
}

/// Such a copy repairs wherever it stopped, of a finished recording and of one
/// that never finished. Of the unfinished one, the frame the copy stopped in
/// read with zeros for its rest, which the repair took for a join it could
/// not place a snapshot at (`JoinWithoutSnapshot`); and a stop within 64 bytes
/// of a frame's end passed for a demo with nothing to repair (#2059).
#[test]
fn a_copy_cut_off_at_full_size_repairs_wherever_it_stopped() {
    let (finished, unfinished) = (
        crate::tests_fixture::fixture(),
        crate::tests_fixture::damaged::unfinished(),
    );
    // `ends`: how much of the zeros the file has. Half of them is a file that
    // grew in steps and ends before its directory.
    for (name, whole, ends) in [
        ("finished", &finished, 1),
        ("unfinished", &unfinished, 1),
        ("shorter", &finished, 2),
    ] {
        for percent in (20..=80).step_by(6) {
            let keep = whole.len() * percent / 100;
            let mut copy = crate::tests_fixture::damaged::padded(whole, keep);
            copy.truncate(keep + (whole.len() - keep) / ends);
            let at = format!("{name}, {percent}%");
            let outcome = repair(&copy).unwrap_or_else(|e| panic!("{at}: {e}"));
            let (bytes, report) = match outcome {
                RepairOutcome::Repaired { bytes, report } => (bytes, report),
                RepairOutcome::NotDamaged => panic!("{at}: nothing to repair"),
                RepairOutcome::Refused { reasons, .. } => panic!("{at}: {reasons:?}"),
            };
            assert!(report.ends_at_last_hole, "{at}: {report:?}");
            assert!(report.joins.is_empty(), "{at}: {report:?}");
            // Of the whole recording where its header says how long it was.
            let there = if name == "unfinished" { 100 } else { percent };
            let off = report.percent_kept() - there as f32;
            assert!(off.abs() < 2.0, "{at}: {report:?}");
            assert_eq!(find_first_hole(&bytes), None, "{at}");
        }
    }
}

/// Where a frame past the middle of `whole` ends, in a byte other than 0: one
/// ending in zeros can't be told from the zeros a stopped copy has after it.
fn frame_end_past_half(whole: &[u8]) -> usize {
    let end = frame_walk::frames_end(whole);
    let (starts, _) = frame_walk::frame_starts(whole, frame_walk::DEMO_HEADER_SIZE, end);
    *starts
        .iter()
        .find(|&&at| at > whole.len() / 2 && whole[at - 1] != 0)
        .expect("a frame past half that ends in a byte other than 0")
}

/// A copy that stopped at full size is called cut off, as the plain cut is:
/// partway through a frame, right at a frame's end, and with fewer zeros than
/// an empty frame has after a recording that never finished, which has no
/// directory to tell them by. Its notice says where it is cut off, not that
/// "the rest (0 KB) does not parse" (#2059).
#[test]
fn a_copy_cut_off_at_full_size_is_called_cut_off() {
    use crate::tests_fixture::damaged;
    let (finished, unfinished) = (crate::tests_fixture::fixture(), damaged::unfinished());
    let mut copies = Vec::new();
    for (name, whole) in [("finished", &finished), ("unfinished", &unfinished)] {
        let edge = frame_end_past_half(whole);
        copies.push((format!("{name}, frame end"), damaged::padded(whole, edge)));
        let inside = damaged::padded(whole, edge + 100);
        copies.push((format!("{name}, partway"), inside));
    }
    let edge = frame_end_past_half(&unfinished);
    for zeros in [9, 100, 477] {
        let mut copy = unfinished[..edge].to_vec();
        copy.resize(edge + zeros, 0);
        copies.push((format!("unfinished, {zeros} zeros"), copy));
    }
    for (name, copy) in copies {
        let read = crate::Analysis::try_from_bytes(&copy).unwrap_or_else(|e| panic!("{name}: {e}"));
        let damage = read
            .demo_info
            .damage
            .unwrap_or_else(|| panic!("{name}: not damaged"));
        assert!(damage.is_cut_off(), "{name}: {damage:?}");
        let summary = damage.summary();
        assert!(
            summary.starts_with("Damaged demo: cut off at "),
            "{name}: {summary}"
        );
        let hole = find_first_hole(&copy).unwrap_or_else(|| panic!("{name}: no hole"));
        assert!(hole.cut_at_hole, "{name}: {hole:?}");
    }
}

/// A copy that stopped right at a frame's end reads to its zeros with no
/// frame broken, and is damaged there as the same plain cut is (#1983,
/// #2059).
#[test]
fn a_copy_that_stopped_at_a_frame_end_is_damaged_and_has_a_hole() {
    use crate::tests_fixture::damaged;
    for (name, whole) in [
        ("finished", crate::tests_fixture::fixture()),
        ("unfinished", damaged::unfinished()),
    ] {
        let keep = frame_end_past_half(&whole);
        let cut = crate::Analysis::try_from_bytes(&whole[..keep]).expect("reads");
        let damage = cut.demo_info.damage.expect(name);
        assert_eq!(
            (damage.byte_offset, damage.bytes_unread),
            (keep as u64, 0),
            "{name}: {keep} is a frame end"
        );
        damaged::assert_reads_as_the_same_cut(&whole, keep);
        let hole = find_first_hole(&damaged::padded(&whole, keep)).expect(name);
        assert_eq!(hole.byte_offset, keep as u64, "{name}");
    }
}

/// The network frame whose messages `span` holds starts this far before them:
/// its header, its fixed part and the messages' length.
const NETWORK_FRAME_HEAD: usize = 9 + 464 + 4;

/// A frame whose messages are damaged a quarter of the way in, and a hole at
/// two thirds: everything before that frame is kept, and the recording after
/// the hole follows. A trim that gave up past 4,096 frames refused the whole
/// demo as one that never reads.
#[test]
fn a_first_stretch_damaged_far_from_its_end_keeps_the_part_before_the_damage() {
    let original = crate::tests_fixture::fixture();
    let mut bytes = message_damaged_fixture_at(1, 4);
    let at = original.len() * 2 / 3;
    bytes[at..at + 100_000].fill(0xEE);
    assert_eq!(kept_up_to(&bytes, 0), damaged_frame_at(1, 4));
    let outcome = repair(&bytes).expect("repairs");
    let RepairOutcome::Repaired { bytes, report } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_eq!(report.holes.len(), 1, "{report:?}");
    assert_every_hole_is_joined(&report);
    assert!(!report.ends_at_last_hole, "{report:?}");
    assert_eq!(find_first_hole(&bytes), None);
}

/// The same after the last hole: the stretch is kept up to the damaged frame,
/// a third of the recording before the end, and the repair says it ends early.
/// All of the stretch was left out.
#[test]
fn a_last_stretch_damaged_far_from_its_end_keeps_the_part_before_the_damage() {
    let original = crate::tests_fixture::fixture();
    let mut bytes = message_damaged_fixture_at(2, 3);
    let at = original.len() / 4;
    bytes[at..at + 100_000].fill(0xEE);
    let outcome = repair(&bytes).expect("repairs");
    let RepairOutcome::Repaired { bytes, report } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_eq!(report.holes.len(), 1, "{report:?}");
    assert_every_hole_is_joined(&report);
    assert!(report.ends_at_last_hole, "{report:?}");
    assert_eq!(find_first_hole(&bytes), None);
    let last_kept = playback_frames(&bytes).last().map(|f| f.0);
    let damaged_at = frame_walk::frame_time(&original, damaged_frame_at(2, 3)).expect("a time");
    assert!(
        last_kept.is_some_and(|t| (damaged_at - 0.1..=damaged_at).contains(&t)),
        "{last_kept:?}, damaged at {damaged_at}"
    );
}

/// A damaged frame 1% into the recording, then a hole: the stretch is kept up
/// to that very frame. A trim that went back in doubling steps dropped all of
/// the good frames before it.
#[test]
fn a_frame_damaged_early_on_keeps_every_frame_before_it() {
    let original = crate::tests_fixture::fixture();
    let mut bytes = message_damaged_fixture_at(1, 100);
    let at = original.len() * 2 / 3;
    bytes[at..at + 100_000].fill(0xEE);
    assert_eq!(kept_up_to(&bytes, 0), damaged_frame_at(1, 100));
    let outcome = repair(&bytes).expect("repairs");
    let RepairOutcome::Repaired { report, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_every_hole_is_joined(&report);
}

/// A small hole and a damaged frame far after it. The recording between them
/// is kept, and the hole gets its join: the packets lost in 3 KB are too few
/// for one, so it is widened by the few it takes.
#[test]
fn a_small_hole_before_a_long_cut_gets_its_join() {
    let original = crate::tests_fixture::fixture();
    let mut bytes = message_damaged_fixture_at(3, 4);
    let at = original.len() / 10;
    bytes[at..at + 3000].fill(0xEE);
    let outcome = repair(&bytes).expect("repairs");
    let RepairOutcome::Repaired { report, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_eq!(report.holes.len(), 1, "{report:?}");
    assert_every_hole_is_joined(&report);
    assert!(report.holes[0].lost_secs < 5.0, "{report:?}");
    assert!(report.percent_kept() > 70.0, "{report:?}");
}

/// A damaged frame 80 packets before a small hole: cut right at it, the
/// packets left out would be too few for the hole to get its join.
#[test]
fn a_cut_close_before_a_small_hole_leaves_room_for_its_join() {
    let original = crate::tests_fixture::fixture();
    let packets = playback_packets(&original);
    let middle = packets.len() * 3 / 10;
    let mut bytes = original.clone();
    let damaged = packets[middle - 80..]
        .iter()
        .find(|packet| packet.len() > NETWORK_FRAME_HEAD + 64)
        .expect("a packet with messages");
    bytes[damaged.start + NETWORK_FRAME_HEAD..damaged.end].fill(0xEE);
    let at = packets[middle].start + 20;
    bytes[at..at + 3000].fill(0xEE);
    assert!(kept_up_to(&bytes, 0) < damaged.start);
    let outcome = repair(&bytes).expect("repairs");
    let RepairOutcome::Repaired { report, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_eq!(report.holes.len(), 1, "{report:?}");
    assert_every_hole_is_joined(&report);
}

/// One damaged frame type, where the recording resumes on a frame the damage
/// reached: its junk packet sequence is no jump, so the hole is still widened
/// for its join. Taken for a jump, the hole got none in 5 of 40 such demos.
#[test]
fn a_one_frame_hole_before_a_long_cut_gets_its_join() {
    let original = crate::tests_fixture::fixture();
    let packets = playback_packets(&original);
    for damaged in [606, 2061, 2352] {
        let mut bytes = message_damaged_fixture_at(3, 4);
        bytes[packets[damaged].start] = 0xEE;
        let outcome = repair(&bytes).expect("repairs");
        let RepairOutcome::Repaired { report, .. } = outcome else {
            panic!("packet {damaged} not repaired: {outcome:?}");
        };
        assert_eq!(report.holes.len(), 1, "packet {damaged}: {report:?}");
        assert_every_hole_is_joined(&report);
        assert!(report.percent_kept() > 70.0, "packet {damaged}: {report:?}");
    }
}

/// A packet damaged right after playback starts, then a small hole: enough
/// packets stay before the hole to join to, and the recording after it starts
/// later instead.
#[test]
fn a_hole_soon_after_the_start_keeps_enough_packets_to_join_to() {
    let original = crate::tests_fixture::fixture();
    let packets = playback_packets(&original);
    for damaged in [4, 20] {
        let mut bytes = original.clone();
        bytes[packets[damaged].start + NETWORK_FRAME_HEAD..packets[damaged].end].fill(0xEE);
        bytes[packets[101].start] = 0xEE;
        let outcome = repair(&bytes).expect("repairs");
        let RepairOutcome::Repaired { report, .. } = outcome else {
            panic!("packet {damaged} not repaired: {outcome:?}");
        };
        assert_every_hole_is_joined(&report);
        assert!(report.percent_kept() > 95.0, "packet {damaged}: {report:?}");
    }
}

/// The first packet of playback damaged: nothing after it can be joined to
/// anything, so the demo is refused as one whose start does not read, cut off
/// or with a hole further on.
#[test]
fn a_demo_whose_first_packet_is_damaged_is_refused() {
    let original = crate::tests_fixture::fixture();
    let packets = playback_packets(&original);
    let mut bytes = original.clone();
    bytes[packets[0].start + NETWORK_FRAME_HEAD..packets[0].end].fill(0xEE);
    for packets_left in [300, packets.len() / 2] {
        let cut_off = &bytes[..packets[packets_left].start + 100];
        assert_eq!(repair(cut_off), Err(RepairError::NothingParses));
    }
    let at = original.len() * 2 / 3;
    bytes[at..at + 100_000].fill(0xEE);
    assert_eq!(repair(&bytes), Err(RepairError::NothingParses));
}

/// A header that says its directory is at 0, with the directory still where
/// it was, and a small hole half-way: the section end and the directory's
/// bytes after the recording are in the run that follows the hole, and cost
/// none of it.
#[test]
fn a_demo_with_no_directory_offset_keeps_what_follows_a_hole() {
    let mut bytes = damaged_fixture(crate::tests_fixture::fixture().len() / 2, 3000);
    bytes[frame_walk::DIRECTORY_OFFSET_POS..frame_walk::DEMO_HEADER_SIZE].fill(0);
    let outcome = repair(&bytes).expect("repairs");
    let RepairOutcome::Repaired { report, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert_eq!(report.holes.len(), 1, "{report:?}");
    assert!(report.percent_kept() > 99.0, "{report:?}");
}

/// A file whose end was never written (zeros, which walk and parse as empty
/// packets), with a damaged frame before that: kept up to the frame.
#[test]
fn a_demo_with_zeros_at_its_end_and_a_damaged_frame_repairs() {
    let mut bytes = message_damaged_fixture_at(3, 4);
    let end = frame_walk::frames_end(&bytes);
    bytes[end * 95 / 100..].fill(0);
    let outcome = repair(&bytes).expect("repairs");
    let RepairOutcome::Repaired { report, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    assert!(report.holes.is_empty(), "{report:?}");
    assert!(report.ends_at_last_hole, "{report:?}");
    assert!(report.percent_kept() > 70.0, "{report:?}");
}

/// The network frames of playback, each from its header to its end.
fn playback_packets(bytes: &[u8]) -> Vec<std::ops::Range<usize>> {
    let end = frame_walk::frames_end(bytes);
    let e0 = frame_walk::entry0_end(bytes, end).expect("signon");
    frame_walk::frame_starts(bytes, e0, end)
        .0
        .into_iter()
        .filter(|at| frame_walk::incoming_sequence(bytes, *at).is_some())
        .map(|at| at..frame_walk::frame_end(bytes, at, end).expect("a whole frame"))
        .collect()
}

/// Where the fixture's network frame `numerator / denominator` of the way
/// through ([`message_damaged_fixture_at`]) starts.
fn damaged_frame_at(numerator: usize, denominator: usize) -> usize {
    let original = crate::tests_fixture::fixture();
    network_payload_at(&original, numerator, denominator).start - NETWORK_FRAME_HEAD
}

/// Where in `bytes` the kept recording stops before hole number `hole`.
fn kept_up_to(bytes: &[u8], hole: usize) -> usize {
    let bridged = bridge::bridge(
        bytes,
        bridge::BridgeHooks {
            progress: &mut |_| {},
            is_cancelled: &|| false,
        },
    )
    .expect("bridges");
    bridged.cuts[hole].stop
}

/// Every hole has its join, and every join its entity snapshot: without one
/// the packets after the hole build on a snapshot from before it, and no check
/// of the result sees that.
fn assert_every_hole_is_joined(report: &RepairReport) {
    assert_eq!(report.joins.len(), report.holes.len(), "{report:?}");
    assert!(report.joins.iter().all(|j| j.snapshot_placed), "{report:?}");
}

/// Finding where a long stretch is damaged is most of the wait on a big demo:
/// the bar moves through it, and a cancel ends it.
#[test]
fn trimming_a_stretch_moves_the_bar_and_hears_a_cancel() {
    let mut bytes = message_damaged_fixture_at(9, 10);
    bytes.truncate(frame_walk::frames_end(&bytes) - 5000);
    let seen = std::cell::RefCell::new(Vec::new());
    let bridge_until = |stop_at: f32| {
        seen.borrow_mut().clear();
        bridge::bridge(
            &bytes,
            bridge::BridgeHooks {
                progress: &mut |f| seen.borrow_mut().push(f),
                is_cancelled: &|| seen.borrow().last().is_some_and(|f| *f >= stop_at),
            },
        )
    };
    bridge_until(f32::INFINITY).expect("bridges");
    let whole = seen.borrow().clone();
    assert!(whole.windows(2).all(|w| w[1] >= w[0]), "{whole:?}");
    let biggest_step = whole.windows(2).map(|w| w[1] - w[0]).fold(0.0, f32::max);
    assert!(biggest_step < 0.1, "{whole:?}");

    for stop_at in [0.2, 0.7] {
        assert_eq!(
            bridge_until(stop_at).err(),
            Some(bridge::BridgeError::Cancelled)
        );
        assert!(seen.borrow().iter().all(|f| *f < 0.95), "{stop_at}");
    }
}

/// As above with the damaged frame near the end: the stretch after the hole is
/// kept up to that frame, and the repair says it ends early.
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

/// The first 40 demos by name in `DOD_ANALYSIS_DEMOS` (or the PRE install's
/// `dod` folder), so that two runs test the same ones, each with only its
/// directory taken away, as a copy cut off right at the end leaves it: each is
/// a hole with no directory, and a repair either writes a demo whose directory
/// reads or fails with an error, never a demo that still has no directory.
/// Prints how many repaired, why each of the others didn't, and which were
/// left out: the ones that can't be read or have no directory to take away.
/// Fails when that is all of them.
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
    let mut demos: Vec<_> = std::fs::read_dir(&folder)
        .unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dem")))
        .collect();
    demos.sort();
    demos.truncate(40);
    assert!(!demos.is_empty(), "no demo in {}", folder.display());
    let (mut repaired, mut failed, mut left_out) = (0, Vec::new(), 0);
    for path in &demos {
        // Named at once, so that a demo that fails the test doesn't hide them.
        let whole = match std::fs::read(path) {
            Ok(whole) if !lost_directory(&whole) => whole,
            Ok(_) => {
                eprintln!("left out, already cut off: {}", path.display());
                left_out += 1;
                continue;
            }
            Err(err) => {
                eprintln!("left out, can't be read: {}: {err}", path.display());
                left_out += 1;
                continue;
            }
        };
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
    eprintln!(
        "{repaired} repaired, {left_out} left out, {} failed:",
        failed.len()
    );
    for line in &failed {
        eprintln!("  {line}");
    }
    assert!(left_out < demos.len(), "every demo was left out");
}

/// #2008: three demos whose recorder's connection lagged, so some of their
/// updates name a packet `playdemo` no longer keeps. Cut off before their end
/// they were refused for those updates; the repair renames them now (#2297).
#[test]
#[ignore = "needs ktps8w8-stealth_ih_saints_h1_p2, solifotw-dbo2 and solifotw-greetz1 (.dem): DOD_ANALYSIS_DEMOS or the PRE install's dod folder"]
fn a_cut_off_demo_of_a_lagging_recording_repairs() {
    for name in [
        "ktps8w8-stealth_ih_saints_h1_p2.dem",
        "solifotw-dbo2.dem",
        "solifotw-greetz1.dem",
    ] {
        let whole = std::fs::read(crate::tests::library_demo(name)).unwrap();
        // The first is in the library as it was found, already cut off.
        let cut = if lost_directory(&whole) {
            &whole[..]
        } else {
            &whole[..frame_walk::frames_end(&whole)]
        };
        match repair(cut) {
            Ok(RepairOutcome::Repaired { bytes, report }) => {
                assert!(!lost_directory(&bytes), "{name}");
                // The lag was in the demo, and was put right.
                assert!(report.stall_updates > 0, "{name}: {report:?}");
            }
            Ok(RepairOutcome::Refused { reasons, .. }) => panic!("{name}: refused {reasons:?}"),
            Ok(RepairOutcome::NotDamaged) => panic!("{name}: not damaged"),
            Err(err) => panic!("{name}: {err}"),
        }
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
    let span = network_payload_at(&bytes, numerator, denominator);
    bytes[span].fill(0xEE);
    bytes
}

/// Where the messages of the network frame `numerator / denominator` of the
/// way through them are in `bytes`.
fn network_payload_at(
    bytes: &[u8],
    numerator: usize,
    denominator: usize,
) -> std::ops::Range<usize> {
    let demo = dem::open_demo_from_bytes(bytes).expect("parses");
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
    spans[spans.len() * numerator / denominator].clone()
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
    // `bridge::END_SLACK_BYTES` left after the last whole frame.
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

/// A repaired demo's playback entry closes on its last frame's clock, as the
/// engine closes one: a demo whose end survived keeps the engine's closing
/// frame, and one cut off gets the repair's. Stamped 0 s, that one left the
/// demo with no length, and its last map with one of 0 in builds whose split
/// didn't read past it (#2368).
#[test]
fn a_repaired_demo_closes_on_its_last_frames_clock() {
    let original = crate::tests_fixture::fixture();
    let damaged = damaged_fixture(original.len() / 2, 300_000);
    let (cut, _) = cut_fixture(20);
    for (name, file) in [("a hole", damaged), ("cut off", cut)] {
        let outcome = repair(&file).expect("repairs");
        let RepairOutcome::Repaired { bytes, .. } = outcome else {
            panic!("{name}: not repaired: {outcome:?}");
        };
        let demo = dem::open_demo_from_bytes(&bytes).expect("parses");
        let frames = &demo.directory.entries[1].frames;
        let [.., last, closing] = &frames[..] else {
            panic!("{name}: {} playback frames", frames.len());
        };
        assert!(
            matches!(closing.frame_data, FrameData::NextSection),
            "{name}"
        );
        assert!(last.time > 60.0, "{name}: {}", last.time);
        // The engine stamps its own a moment after the last frame: a demo
        // whose end survived keeps that one.
        assert!(
            (0.0..1.0).contains(&(closing.time - last.time)) && closing.frame >= last.frame,
            "{name}: closes at {} ({}) after {} ({})",
            closing.time,
            closing.frame,
            last.time,
            last.frame
        );
        // The length the Analyzer shows: 0, so none, after a 0 s closing frame.
        let length = crate::DemoInfo::from(&demo).playback_time;
        assert!(
            (length - last.time).abs() < 1.0,
            "{name}: {length} s long, ends at {}",
            last.time
        );
    }
}

/// A cut-off file whose last whole frame is one the damage reached, stamped
/// far ahead: the repair's closing frame takes the clock of the frames
/// around it, not that one's, or Repair & Split would read the last map as
/// hours long (#2368).
#[test]
fn a_cut_off_demo_closes_on_the_recordings_clock_not_a_damaged_last_frame() {
    let (mut cut, k) = cut_fixture(20);
    let end = frame_walk::frames_end(&cut);
    let (starts, _) = frame_walk::frame_starts(&cut, frame_walk::DEMO_HEADER_SIZE, end);
    let (damaged, before) = (starts[k - 1], starts[k - 2]);
    let recording_ends = frame_walk::frame_time(&cut, before).expect("a time");
    cut[damaged + 1..damaged + 5].copy_from_slice(&50_000f32.to_le_bytes());
    let outcome = repair(&cut).expect("repairs");
    let RepairOutcome::Repaired { bytes, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    let demo = dem::open_demo_from_bytes(&bytes).expect("parses");
    let closing = demo.directory.entries[1].frames.last().expect("frames");
    assert!(matches!(closing.frame_data, FrameData::NextSection));
    assert!(
        (closing.time - recording_ends).abs() < 1.0,
        "closes at {} after frames at {recording_ends}",
        closing.time
    );
}

/// A sparse recording (a low `fps_max`, a thin HLTV feed) has few frames a
/// second, so the last couple of dozen span seconds: the closing frame still
/// takes the last frame's clock, not one a second before it, or Repair &
/// Split reads the last map short (#2368).
#[test]
fn a_sparse_cut_off_demo_closes_on_its_last_frames_clock() {
    let (mut cut, _) = cut_fixture(20);
    let end = frame_walk::frames_end(&cut);
    let e0 = frame_walk::entry0_end(&cut, end).expect("a signon");
    let (starts, _) = frame_walk::frame_starts(&cut, e0, end);
    let first = frame_walk::frame_time(&cut, starts[0]).expect("a time");
    // Ten timed frames a second, from the first playback frame on.
    let mut last_time = first;
    for (i, &at) in starts.iter().enumerate() {
        if cut[at] != frame_walk::NEXT_SECTION && cut[at] != 255 {
            last_time = first + i as f32 * 0.1;
            cut[at + 1..at + 5].copy_from_slice(&last_time.to_le_bytes());
        }
    }
    let last_whole = frame_walk::frame_time(&cut, starts[starts.len() - 1]).expect("a time");
    assert_eq!(last_whole, last_time);
    let outcome = repair(&cut).expect("repairs");
    let RepairOutcome::Repaired { bytes, .. } = outcome else {
        panic!("not repaired: {outcome:?}");
    };
    let demo = dem::open_demo_from_bytes(&bytes).expect("parses");
    let closing = demo.directory.entries[1].frames.last().expect("frames");
    assert!(matches!(closing.frame_data, FrameData::NextSection));
    assert!(
        (closing.time - last_whole).abs() < 0.01,
        "closes at {} after a last frame at {last_whole}",
        closing.time
    );
}
