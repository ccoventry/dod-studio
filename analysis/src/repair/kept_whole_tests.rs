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
    assert!(!hole.cut_at_hole && !hole.missing_end, "{hole:?}");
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
