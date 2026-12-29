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
                b[end + 100..end + 120].fill(0xEE);
            }),
        ),
    ] {
        assert!(lost_directory(&bytes), "{case}");
        let hole = find_first_hole(&bytes).unwrap();
        assert!(!hole.cut_at_hole, "{case}: {hole:?}");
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
