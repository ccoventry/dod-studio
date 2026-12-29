//! What a repair may never leave out without a word: every frame that reads
//! comes back, and the share it says it kept is of the whole recording.

use super::frame_walk::{DEMO_HEADER_SIZE, DIRECTORY_OFFSET_POS, NEXT_SECTION};
use super::tests::{playback_frames, repair};
use super::*;

/// The report and frames of a repair that has to go through.
fn repaired(bytes: &[u8]) -> (RepairReport, Vec<(f32, i32)>) {
    match repair(bytes).expect("repairs") {
        RepairOutcome::Repaired { bytes, report } => (report, playback_frames(&bytes)),
        other => panic!("not repaired: {other:?}"),
    }
}

/// Where a frame of type `kind` past `share` of the fixture's frames starts.
fn frame_of_type(whole: &[u8], kind: u8, share: f64) -> usize {
    let end = frame_walk::frames_end(whole);
    let (starts, _) = frame_walk::frame_starts(whole, DEMO_HEADER_SIZE, end);
    let from = (starts.len() as f64 * share) as usize;
    *starts[from..]
        .iter()
        .find(|&&at| whole[at] == kind)
        .unwrap()
}

/// Damage that reads as the end of a directory entry ends the recording for
/// the game and the parser: everything after it was left out, up to a tenth
/// of the demo without a word.
#[test]
fn damage_that_reads_as_a_section_end_ends_nothing() {
    let whole = crate::tests_fixture::fixture();
    let frames = playback_frames(&whole);
    for share in [0.8, 0.91] {
        let mut bytes = whole.clone();
        let at = frame_of_type(&whole, 4, share);
        bytes[at] = NEXT_SECTION;
        bytes[at + 9..at + 41].fill(0xEE);
        let (report, kept) = repaired(&bytes);
        assert!(kept.len() + 20 >= frames.len(), "{share}: {report:?}");
        assert_eq!(kept.last(), frames.last(), "{share}");
        assert!(report.checks.frames >= kept.len());
    }
}

/// Behind a stray section end the rest of its frame can read as a packet of any
/// number, which got thousands of filler packets to join it to the recording.
/// Its time gives it away, though in the first second no time is far off.
#[test]
fn a_section_end_in_the_first_second_gets_no_filler() {
    let whole = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../test-fixtures/dodstudio_benchmark_anzio.dem"
    ))
    .unwrap();
    let end = frame_walk::frames_end(&whole);
    let e0 = frame_walk::entry0_end(&whole, end).unwrap();
    let (starts, _) = frame_walk::frame_starts(&whole, e0, end);
    for frame in [24, 30, 35] {
        assert_eq!(whole[starts[frame]], 4);
        let mut bytes = whole.clone();
        bytes[starts[frame]] = NEXT_SECTION;
        bytes[DIRECTORY_OFFSET_POS..DEMO_HEADER_SIZE].fill(0);
        let (report, _) = repaired(&bytes);
        assert!(report.checks.frames < starts.len(), "{frame}: {report:?}");
    }
}

/// A result that parses to fewer frames than were kept is never returned,
/// however few are missing.
#[test]
fn one_frame_missing_from_the_result_refuses_it() {
    let mut report = RepairReport::default();
    report.checks.frames = 99_999;
    let missing = Refusal::FramesLost {
        kept: 100_000,
        parsed: 99_999,
    };
    assert_eq!(refusals(&report, 100_000), [missing]);
    assert_eq!(refusals(&report, 99_999), []);
}

/// The frame a zeroed block starts in keeps its header and reads, half of it
/// zeros; kept, everything after the gap was judged against it.
#[test]
fn a_zeroed_block_anywhere_is_repaired() {
    let whole = crate::tests_fixture::fixture();
    let end = frame_walk::frames_end(&whole);
    let e0 = frame_walk::entry0_end(&whole, end).unwrap();
    // Not in the last frames, too few to resume in.
    let room = end - e0 - 1_500_000;
    for i in 0..12 {
        let mut bytes = whole.clone();
        let at = (e0 + 200_000 + room / 12 * i) / 4096 * 4096;
        bytes[at..at + 4096].fill(0);
        let (report, _) = repaired(&bytes);
        assert!(report.joins.len() <= 1, "at {at}: {report:?}");
        assert!(report.percent_kept() > 99.0, "at {at}: {report:?}");
    }
}

/// A header that names a place inside the recording as its directory: the
/// recording still runs on to where the directory is.
#[test]
fn a_damaged_directory_address_ends_no_recording() {
    let whole = crate::tests_fixture::fixture();
    let mut bytes = whole.clone();
    bytes[DIRECTORY_OFFSET_POS + 2] = 0x10;
    assert!(lost_directory(&bytes));
    let hole = find_first_hole(&bytes).unwrap();
    assert!(hole.all_there && hole.wrong_address, "{hole:?}");
    assert!(!hole.missing_end, "{hole:?}");
    let (report, kept) = repaired(&bytes);
    assert_eq!(kept, playback_frames(&whole));
    assert!(!report.ends_at_last_hole, "{report:?}");
    // With the directory gone too, the frames still say where they end.
    let end = frame_walk::frames_end(&whole);
    bytes.truncate(end);
    assert_eq!(repaired(&bytes).1.len(), kept.len());
}

/// The share kept is of the recording there was, not of what is left of it.
#[test]
fn a_demo_cut_in_half_has_half_of_it_kept() {
    let whole = crate::tests_fixture::fixture();
    let mut bytes = whole[..whole.len() / 2].to_vec();
    let (report, _) = repaired(&bytes);
    assert!((45.0..55.0).contains(&report.percent_kept()), "{report:?}");
    bytes.resize(whole.len(), 0);
    let (report, _) = repaired(&bytes);
    assert!((45.0..55.0).contains(&report.percent_kept()), "{report:?}");
}

/// Where the directory of `whole` is.
fn directory_of(whole: &[u8]) -> usize {
    frame_walk::frames_end(whole)
}

/// The fixture with the entries `extra` picks of it recorded once more behind
/// it, as `appenddemo` joins two recordings.
fn joined(extra: impl Fn(&mut Vec<dem::types::DirectoryEntry>)) -> Vec<u8> {
    let whole = crate::tests_fixture::fixture();
    let mut demo = dem::open_demo_from_bytes(&whole).unwrap();
    extra(&mut demo.directory.entries);
    demo.write_to_bytes_reusing_source_cancellable(&whole, &|| false)
        .unwrap()
        .unwrap()
}

fn refused_for(bytes: &[u8]) -> Vec<Refusal> {
    match repair(bytes).expect("a verdict") {
        RepairOutcome::Refused { reasons, .. } => reasons,
        other => panic!("not refused: {other:?}"),
    }
}

/// Two recordings were pressed into one entry, whose clock jumped back to 0:
/// the second went by at once, and the repair said nothing was lost.
#[test]
fn a_joined_demo_keeps_both_recordings_or_is_refused() {
    let playback_again = joined(|entries| entries.push(entries[1].clone()));
    let both_again = joined(|entries| entries.extend(entries.clone()));
    for bytes in [playback_again, both_again] {
        assert_eq!(repair(&bytes), Ok(RepairOutcome::NotDamaged));
        // Its address alone damaged: the demo it was, byte for byte.
        let mut moved = bytes.clone();
        moved[DIRECTORY_OFFSET_POS + 2] ^= 0x11;
        assert!(lost_directory(&moved));
        let RepairOutcome::Repaired { bytes: out, report } = repair(&moved).unwrap() else {
            panic!("not repaired");
        };
        assert!(out == bytes);
        assert_eq!(report.percent_kept(), 100.0);
        assert!(!report.ends_at_last_hole && report.holes.is_empty());
        // A gap, or no directory to tell the recordings apart by.
        let mut gap = bytes.clone();
        let at = bytes.len() / 5;
        gap[at..at + 8192].fill(0xEE);
        assert_eq!(refused_for(&gap), [Refusal::SeveralRecordings]);
        let mut cut = bytes[..directory_of(&bytes)].to_vec();
        cut[DIRECTORY_OFFSET_POS..DEMO_HEADER_SIZE].fill(0);
        assert_eq!(refused_for(&cut), [Refusal::SeveralRecordings]);
    }
}

/// An appended entry with its closing frame alone holds no recording.
#[test]
fn an_empty_appended_entry_is_no_second_recording() {
    let mut bytes = joined(|entries| {
        let mut empty = entries[1].clone();
        empty.frames = vec![empty.frames.last().unwrap().clone()];
        entries.push(empty);
    });
    let at = bytes.len() / 2;
    bytes[at..at + 8192].fill(0xEE);
    let (report, _) = repaired(&bytes);
    assert_eq!(report.holes.len(), 1, "{report:?}");
}

/// Any damage to the address, with the directory where it was.
#[test]
fn no_wrong_address_moves_the_end_of_the_frames() {
    let whole = crate::tests_fixture::fixture();
    let end = directory_of(&whole);
    let mut bytes = whole.clone();
    for at in DIRECTORY_OFFSET_POS..DEMO_HEADER_SIZE {
        for value in 0..=u8::MAX {
            bytes[at] = value;
            assert_eq!(frame_walk::frames_end(&bytes), end, "byte {at} = {value}");
            assert!(!missing_end(&bytes), "byte {at} = {value}");
        }
        bytes[at] = whole[at];
    }
    // Past the end of the file, with a gap too.
    bytes[DEMO_HEADER_SIZE - 1] = 0x40;
    let at = end / 2;
    bytes[at..at + 5000].fill(0xEE);
    let (report, _) = repaired(&bytes);
    assert!(report.percent_kept() > 99.0, "{report:?}");
    assert!(!find_first_hole(&bytes).unwrap().missing_end);
}

/// Every frame is there up to the one that closes the recording: nothing
/// breaks, and nothing was cut off.
#[test]
fn a_demo_that_lost_only_its_directory_ends_where_it_ended() {
    let whole = crate::tests_fixture::fixture();
    let frames = playback_frames(&whole);
    let end = directory_of(&whole);
    let with = |damage: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = whole.clone();
        damage(&mut bytes);
        bytes
    };
    for (case, bytes) in [
        ("cut off", with(&|b| b.truncate(end))),
        ("half of it", with(&|b| b.truncate(end + 100))),
        ("zeros", with(&|b| b[end..].fill(0))),
        ("rubble", with(&|b| b[end..].fill(0xEE))),
        ("an entry's place", with(&|b| b[end + 4 + 92 + 87] = 0x7F)),
        (
            "and its address",
            with(&|b| {
                b[DIRECTORY_OFFSET_POS + 2] ^= 0x11;
                b[end + 180..end + 184].fill(0xEE);
            }),
        ),
        (
            "its count and its address",
            with(&|b| {
                b[DIRECTORY_OFFSET_POS..DEMO_HEADER_SIZE].fill(0);
                b[end + 2] = 0x77;
            }),
        ),
    ] {
        assert!(lost_directory(&bytes), "{case}");
        let hole = find_first_hole(&bytes).unwrap();
        assert!(hole.all_there && hole.cut_at_hole, "{case}: {hole:?}");
        assert!(!hole.wrong_address && !hole.missing_end, "{case}: {hole:?}");
        let (report, kept) = repaired(&bytes);
        assert!(!report.ends_at_last_hole, "{case}: {report:?}");
        assert_eq!(kept.len(), frames.len(), "{case}");
        assert_eq!(kept.last(), frames.last(), "{case}");
    }
}

/// The frame that closes the playback alone is no recording to save.
#[test]
fn a_demo_cut_off_at_its_signon_has_nothing_to_repair() {
    let whole = crate::tests_fixture::fixture();
    let e0 = frame_walk::entry0_end(&whole, directory_of(&whole)).unwrap();
    assert_eq!(repair(&whole[..e0]), Err(RepairError::NothingParses));
    // Nor with its directory there, damaged, and behind a wrong address.
    let mut nothing = whole[..e0].to_vec();
    nothing.extend_from_slice(&whole[e0 - 9..e0]);
    nothing.extend_from_slice(&whole[directory_of(&whole)..]);
    let at = nothing.len() - 40;
    nothing[at..].fill(0xEE);
    nothing[DIRECTORY_OFFSET_POS + 2] ^= 0x11;
    assert_eq!(repair(&nothing), Err(RepairError::NothingParses));
}

/// A block near the end that reads as nothing, with the address damaged too:
/// the directory at the end of the file doesn't make the recording whole.
#[test]
fn a_break_ahead_of_a_directory_is_said() {
    let whole = crate::tests_fixture::fixture();
    let end = directory_of(&whole);
    let mut bytes = whole.clone();
    bytes[DIRECTORY_OFFSET_POS + 2] ^= 0x11;
    bytes[end - 200_000..end - 9].fill(0xEE);
    let (report, kept) = repaired(&bytes);
    assert!(kept.len() < playback_frames(&whole).len());
    assert!(report.ends_at_last_hole, "{report:?}");
    // A frame turned into a section end right ahead of the break is no end.
    let mut bytes = whole.clone();
    let at = frame_of_type(&whole, 4, 0.9);
    bytes[at] = NEXT_SECTION;
    bytes[at + 9..].fill(0xEE);
    assert!(repaired(&bytes).0.ends_at_last_hole);
}

/// The network frame a demo is cut off behind can end in bytes that read as a
/// section end.
#[test]
fn a_cut_behind_bytes_that_look_like_a_section_end_is_still_a_cut() {
    let whole = crate::tests_fixture::fixture();
    let end = directory_of(&whole);
    let e0 = frame_walk::entry0_end(&whole, end).unwrap();
    let (starts, _) = frame_walk::frame_starts(&whole, e0, end);
    let looks_closed: Vec<usize> = (starts.iter().skip(1).copied())
        .filter(|&at| directory::follows_a_section_end(&whole, at))
        .collect();
    assert!(looks_closed.len() > 10, "{}", looks_closed.len());
    for at in [looks_closed[0], looks_closed[looks_closed.len() / 2]] {
        let mut cut = whole[..at].to_vec();
        cut[DIRECTORY_OFFSET_POS..DEMO_HEADER_SIZE].fill(0);
        assert!(!find_first_hole(&cut).unwrap().all_there, "{at}");
        assert!(repaired(&cut).0.ends_at_last_hole, "{at}");
    }
}

/// The type of one of the last frames damaged into a section end, in a demo
/// without its directory: the few frames behind it are not a directory.
#[test]
fn a_break_right_before_the_end_is_said() {
    let whole = crate::tests_fixture::fixture();
    let end = directory_of(&whole);
    let (starts, _) = frame_walk::frame_starts(&whole, DEMO_HEADER_SIZE, end);
    for back in [3, 10, 25, 40] {
        let at = starts[starts.len() - back];
        for case in ["address", "both", "cut off"] {
            let mut bytes = whole.clone();
            bytes[at] = NEXT_SECTION;
            match case {
                "address" => bytes[DIRECTORY_OFFSET_POS + 2] ^= 0x11,
                "both" => {
                    bytes[DIRECTORY_OFFSET_POS + 2] ^= 0x11;
                    bytes[end + 180..end + 184].fill(0xEE);
                }
                _ => bytes.truncate(end),
            }
            let (report, kept) = repaired(&bytes);
            let all = playback_frames(&whole).len();
            // One frame is the damaged one itself.
            assert!(
                report.ends_at_last_hole || kept.len() + 2 >= all,
                "{back} {case}: {} of {all}, {report:?}",
                kept.len()
            );
        }
    }
}

/// An old block of the recording written over a later part of it (a file put
/// together again by a recovery tool) is cut out, not taken for a second
/// recording, and its clock never plays.
#[test]
fn an_old_block_of_the_recording_is_cut_out() {
    let whole = crate::tests_fixture::fixture();
    let end = directory_of(&whole);
    let e0 = frame_walk::entry0_end(&whole, end).unwrap();
    let mut left_out = 0;
    for (from, to) in [
        (e0, end / 2),
        (e0 + 1000, end / 2 + 77),
        (end / 4, end / 2),
        (end / 4 + 333, end / 2),
    ] {
        let mut bytes = whole.clone();
        bytes.copy_within(from..from + 500_000, to);
        let (out, report) = match repair(&bytes).unwrap() {
            RepairOutcome::Repaired { bytes, report } => (bytes, report),
            // The frame the block starts in kept its time and lost its place
            // among the packets, which no join can use.
            RepairOutcome::Refused { reasons, .. } => {
                assert!(!reasons.contains(&Refusal::SeveralRecordings), "{from}");
                continue;
            }
            RepairOutcome::NotDamaged => panic!("{from}: not damaged"),
        };
        assert!(report.percent_kept() > 90.0, "{from}: {report:?}");
        assert!(
            steps_back(&playback_frames(&out)) <= 1.0,
            "{from}: {report:?}"
        );
        left_out += usize::from(report.percent_kept() < 97.0);
    }
    assert!(left_out > 0);
}

/// How far the clock of `frames` steps back at most, one damaged frame aside.
fn steps_back(frames: &[(f32, i32)]) -> f32 {
    let times: Vec<f32> = frames.iter().map(|f| f.0).filter(|t| *t > 0.0).collect();
    (times.windows(40).step_by(20))
        .map(|w| w[0] - w[39])
        .fold(0.0, f32::max)
}

/// No directory, and a gap over the join of two recordings that the second one
/// resumes well into: its clock never gets back to where the first one's was.
#[test]
fn a_gap_over_the_join_of_two_recordings_is_refused() {
    let bytes = joined(|entries| entries.push(entries[1].clone()));
    let join = directory_of(&crate::tests_fixture::fixture());
    let mut cut = bytes[..directory_of(&bytes)].to_vec();
    cut[DIRECTORY_OFFSET_POS..DEMO_HEADER_SIZE].fill(0);
    cut[join - 100_000..join + 3_000_000].fill(0xEE);
    assert_eq!(refused_for(&cut), [Refusal::SeveralRecordings]);
}

/// The repair of one recording with a block of it written over another part:
/// how much it kept, and that its clock runs on.
fn kept_of_one_recording(bytes: &[u8]) -> f32 {
    let RepairOutcome::Repaired { bytes, report } = repair(bytes).unwrap() else {
        panic!("not repaired");
    };
    let back = steps_back(&playback_frames(&bytes));
    assert!(back <= 1.0, "{back} s back: {report:?}");
    report.percent_kept()
}

/// One recording is never called two: an old block up to its end, one from
/// later on over an earlier part, one that holds the signon and its load times,
/// and blocks whose edge lines up with the frames, which left no gap to see.
#[test]
fn a_block_of_the_recording_is_never_taken_for_a_second_one() {
    let whole = crate::tests_fixture::fixture();
    let end = directory_of(&whole);
    let e0 = frame_walk::entry0_end(&whole, end).unwrap();
    let (starts, _) = frame_walk::frame_starts(&whole, e0, end);
    let frame_past = |at: usize| starts[starts.partition_point(|start| *start < at)];
    let block = |from: usize, to: usize, length: usize| {
        let mut bytes = whole.clone();
        bytes.copy_within(from..from + length, to);
        kept_of_one_recording(&bytes)
    };
    let length = 1_000_000;
    let to_the_end = block(end / 4, end - 9 - length, length);
    assert!((88.0..93.0).contains(&to_the_end), "{to_the_end}");
    let later = block(end * 3 / 4, end / 4, length);
    assert!(later > 85.0, "{later}");
    let signon = block(DEMO_HEADER_SIZE, end / 2, length);
    assert!((88.0..93.0).contains(&signon), "{signon}");
    // Aligned at its start, and at its end.
    let (from, to) = (frame_past(end / 8), frame_past(end * 11 / 16));
    let start = block(from, to, length);
    assert!((88.0..93.0).contains(&start), "{start}");
    let stop = frame_past(from + length);
    let far = frame_past(to + length);
    let far_edge = block(from, far - (stop - from), stop - from);
    assert!((88.0..93.0).contains(&far_edge), "{far_edge}");
}

/// Two recordings without a directory and with two gaps: the start of the
/// second one is no old block of the first, whose frames it doesn't hold.
#[test]
fn a_second_recording_with_two_gaps_is_no_old_block() {
    let whole = crate::tests_fixture::fixture();
    let end = directory_of(&whole);
    let e0 = frame_walk::entry0_end(&whole, end).unwrap();
    let (starts, _) = frame_walk::frame_starts(&whole, e0, end);
    // The same moments a little later: another recording's.
    let mut second = whole[..end].to_vec();
    for &at in &starts {
        let time = frame_walk::frame_time(&second, at).unwrap() + 0.01;
        second[at + 1..at + 5].copy_from_slice(&time.to_le_bytes());
    }
    let tenth = starts[starts.len() / 10];
    let mut bytes = whole[..tenth].to_vec();
    bytes.extend_from_slice(&second[e0..]);
    bytes[DIRECTORY_OFFSET_POS..DEMO_HEADER_SIZE].fill(0);
    bytes[tenth - 4000..tenth + 4000].fill(0xEE);
    let past_the_first = tenth + (tenth - e0) + 500_000;
    bytes[past_the_first..past_the_first + 8192].fill(0xEE);
    assert_eq!(refused_for(&bytes), [Refusal::SeveralRecordings]);
}

/// The directory lists both recordings, so nothing is searched: the second
/// one's frames never parse behind the first one's signon, and trying each
/// took minutes.
#[test]
fn a_joined_demo_with_a_gap_is_refused_at_once() {
    let mut bytes = joined(|entries| entries.push(entries[1].clone()));
    let at = bytes.len() * 3 / 4;
    bytes[at..at + 8192].fill(0xEE);
    let checks = std::cell::Cell::new(0);
    let outcome = repair_demo(
        &bytes,
        RepairHooks {
            progress: &mut |_| {},
            is_cancelled: &|| {
                checks.set(checks.get() + 1);
                checks.get() > 20
            },
        },
    );
    let Ok(RepairOutcome::Refused { reasons, .. }) = outcome else {
        panic!("not refused: {outcome:?}");
    };
    assert_eq!(reasons, [Refusal::SeveralRecordings]);
}

/// A block in the wrong place whose own place is damaged too: its frames are in
/// the file once, and the demo's directory still lists one recording.
#[test]
fn a_block_whose_original_is_gone_is_left_out() {
    let whole = crate::tests_fixture::fixture();
    let end = directory_of(&whole);
    for (from, to) in [(end / 4, end * 5 / 8), (end * 3 / 4, end / 4)] {
        let mut bytes = whole.clone();
        bytes.copy_within(from..from + 1_000_000, to);
        bytes[from..from + 1_000_000].fill(0xEE);
        let kept = kept_of_one_recording(&bytes);
        assert!((75.0..90.0).contains(&kept), "{from}: {kept}");
    }
}

/// A good recording's clock can start over early in its play, with no gap
/// there. It is one recording, of which a gap later on costs only itself.
#[test]
fn a_clock_that_starts_over_early_is_kept() {
    let whole = crate::tests_fixture::fixture();
    let end = directory_of(&whole);
    let e0 = frame_walk::entry0_end(&whole, end).unwrap();
    let (starts, _) = frame_walk::frame_starts(&whole, e0, end);
    let far = starts[starts.len() * 3 / 4];
    let soon = starts[30_000] + 1_500_000;
    for (early, later, gap) in [
        (400, 1000.0, far),
        (400, 20.0, far),
        (30_000, 200.0, far),
        (30_000, 20.0, soon),
    ] {
        let mut bytes = whole.clone();
        for &at in &starts[..early] {
            let time = frame_walk::frame_time(&bytes, at).unwrap() + later;
            bytes[at + 1..at + 5].copy_from_slice(&time.to_le_bytes());
        }
        bytes[gap..gap + 8192].fill(0xEE);
        let (report, _) = repaired(&bytes);
        assert!(report.percent_kept() > 99.0, "{early}: {report:?}");
    }
}

/// The same with a gap over the place where the clock starts over, and another
/// soon behind it: the play between them is no old block, however short the
/// start before it is. Without a way to keep both, nothing is saved.
#[test]
fn a_gap_over_an_early_restart_costs_no_good_part() {
    let whole = crate::tests_fixture::fixture();
    let end = directory_of(&whole);
    let e0 = frame_walk::entry0_end(&whole, end).unwrap();
    let (starts, _) = frame_walk::frame_starts(&whole, e0, end);
    for (early, second_gap) in [(400, 1_500_000), (400, 3_000_000), (3_000, 1_500_000)] {
        let mut bytes = whole.clone();
        for &at in &starts[..early] {
            let time = frame_walk::frame_time(&bytes, at).unwrap() + 20.0;
            bytes[at + 1..at + 5].copy_from_slice(&time.to_le_bytes());
        }
        let restart = starts[early];
        let gap = restart + second_gap;
        bytes[gap..gap + 8192].fill(0xEE);
        let no_gap_at_it = bytes.clone();
        bytes[restart - 3000..restart + 3000].fill(0xEE);
        for bytes in [bytes, no_gap_at_it] {
            match repair(&bytes).unwrap() {
                RepairOutcome::Repaired { report, .. } => {
                    assert!(report.percent_kept() > 98.0, "{early}: {report:?}");
                }
                RepairOutcome::Refused { reasons, .. } => {
                    assert_eq!(reasons, [Refusal::SeveralRecordings], "{early}");
                }
                RepairOutcome::NotDamaged => panic!("{early}: not damaged"),
            }
        }
    }
}
