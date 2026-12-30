//! Re-encoding whole demos from their parsed messages gives back the bytes the
//! game wrote: the test on a folder of real recordings, which CI doesn't have,
//! and what it says of a damaged or an unfinished one, on copies of
//! `ci_fixture.dem`, which CI runs.

use crate::demo_parser::{ParseDamage, zeros_from_a_stopped_copy};
use crate::types::{Demo, Frame, FrameData, MessageDataParseMode};
use crate::{fixtures::unfinished_recording, open_demo_from_bytes};
use std::io::Write;

/// Where two files first differ, and how long each is, or `None` when
/// they're the same: a 10 MB `assert_eq!` on the bytes prints nothing
/// anyone can read.
pub(crate) fn first_difference(written: &[u8], source: &[u8]) -> Option<(usize, usize, usize)> {
    if written == source {
        return None;
    }
    let at = written
        .iter()
        .zip(source)
        .position(|(a, b)| a != b)
        .unwrap_or(written.len().min(source.len()));
    Some((at, written.len(), source.len()))
}

/// The fixture's round trip, on more and longer demos than CI carries:
/// `DOD_ROUNDTRIP_DEMO` (a `.dem` or a folder of them), else an even
/// spread of six from the PRE install's `dod` folder. Ignored because CI
/// has neither: `cargo test -p dem --release -- --ignored many_real_recordings`.
///
/// Three differences are allowed, and printed:
/// - A demo DoD Studio wrote before the writer kept the engine's frame counts
///   (one with a nonzero LOADING count, #1271) keeps its old counts, so they
///   are not compared.
/// - A copy DoD Studio patched for a capture (`primer_test.dem`, by its
///   numbers) counts the command frames that the patcher added, which the
///   engine never counts: `native`'s `StreamPatcher` adds them to the count it
///   found. So a count may be too high by as many command frames as the entry
///   holds, and wrong in no other way ([`counts_added_commands`]).
/// - An entry whose bytes run on past its first `NextSection` (a second
///   `NextSection`, in `ktps8w7-warchyld_over_harr_h1.dem`'s LOADING) loses
///   that tail: the parser ends an entry at its first `NextSection`, as the
///   engine does when it jumps to the next entry's offset there, so the
///   engine never reads it either (`docs/goldsrc_viewdemo.md` §2).
///
/// Every other byte must come back as it was.
///
/// One odd file never hides the demos after it (#2140): the test goes through
/// the whole folder, then names every demo that came back changed and every
/// one it skipped because it doesn't parse. It fails when one changed, and
/// when it skipped too many ([`too_many_skipped`]).
#[test]
#[ignore = "re-encodes more and longer demos than CI carries: DOD_ROUNDTRIP_DEMO or the PRE install's dod folder"]
fn many_real_recordings_re_encode_byte_for_byte() {
    let source = std::env::var_os("DOD_ROUNDTRIP_DEMO")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod",
            )
        });
    let demos = roundtrip_demos(&source);
    assert!(
        !demos.is_empty(),
        "no demos in {}: set DOD_ROUNDTRIP_DEMO to a .dem or a folder",
        source.display()
    );

    let (mut same, mut skipped, mut changed, mut counts) = (0, vec![], vec![], vec![]);
    for path in &demos {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        match round_trip(&bytes) {
            RoundTrip::Same(notes) => {
                same += 1;
                println!("{}: {} bytes, the same{notes}", path.display(), bytes.len());
                if notes.contains("too high") {
                    counts.push(format!("{}:{notes}", path.display()));
                }
            }
            RoundTrip::Unreadable(why) => skipped.push(format!("{}: {why}", path.display())),
            RoundTrip::Changed(why) => changed.push(format!("{}: {why}", path.display())),
        }
    }
    let summary = format!(
        "{same} demos came back the same, {} changed, {} don't parse.\nChanged:\n{}\nDon't parse:\n{}\nThe same, but for a frame count:\n{}\n",
        changed.len(),
        skipped.len(),
        changed.join("\n"),
        skipped.join("\n"),
        counts.join("\n")
    );
    // Straight to stderr: the test runner hides what `println!` says when a
    // test passes, and what was let through is to be seen then too.
    std::io::stderr().write_all(summary.as_bytes()).unwrap();
    assert!(changed.is_empty(), "re-encoding changed demos:\n{summary}");
    assert!(
        !too_many_skipped(demos.len(), skipped.len()),
        "too many demos don't parse, which points at the parser:\n{summary}"
    );
}

/// Whether so many of `demos` didn't parse that the parser is the likely
/// cause and not a few damaged files: all of them, or more than one in fifty
/// (one is always allowed when others were compared).
fn too_many_skipped(demos: usize, skipped: usize) -> bool {
    skipped >= demos || skipped > (demos / 50).max(1)
}

/// What re-encoding one demo came to.
#[derive(Debug)]
enum RoundTrip {
    /// The same bytes, with what was allowed to differ.
    Same(String),
    /// It doesn't parse, with the reason: nothing to compare.
    Unreadable(String),
    /// Parsed and written back differently, or not written at all.
    Changed(String),
}

/// Parses `source`, writes it back and compares the two.
fn round_trip(source: &[u8]) -> RoundTrip {
    if source.get(540..544) == Some(&[0; 4][..]) {
        return round_trip_unfinished(source);
    }
    let demo = match open_demo_from_bytes(source) {
        Ok(demo) => demo,
        Err(e) => return RoundTrip::Unreadable(e.to_string()),
    };
    outcome(&demo, |written| {
        assert_same_but_allowed(written, source, &demo)
    })
}

/// [`round_trip`] for a recording that never finished: its header names no
/// directory, since the game writes that last. It is compared up to the frame
/// it was cut off in. The strict parse can't say where that is, and refuses
/// some cuts whole, so this one reads with the tolerant parse.
fn round_trip_unfinished(source: &[u8]) -> RoundTrip {
    let (demo, damage) = match Demo::parse_from_bytes_tolerant(source, MessageDataParseMode::Parse)
    {
        Ok(read) => read,
        Err(e) => return RoundTrip::Unreadable(e.to_string()),
    };
    let read_to = match damage {
        None => zeros_from_a_stopped_copy(source, 0).unwrap_or(source.len()),
        Some(damage) if is_the_cut(&damage, source) => damage.byte_offset,
        Some(damage) => return RoundTrip::Unreadable(damage.reason),
    };
    outcome(&demo, |written| {
        assert_same_unfinished(written, source, read_to, writer_closes(&demo))
    })
}

/// Whether an unfinished recording was read as far as it goes: what is left is
/// one frame that the file ends in, or zeros. A damaged length halfway also
/// says that the file ends, with more left than a frame holds.
fn is_the_cut(damage: &ParseDamage, source: &[u8]) -> bool {
    /// A network frame's header, `demo_info`, sequence info and message
    /// length, and the most message bytes the parser takes.
    const LONGEST_FRAME: usize = 9 + 464 + 4 + 65_536;
    let file_ends = damage.reason.contains("the file ends partway")
        || damage.reason.contains("runs past the end of the file");
    (file_ends && damage.bytes_unread <= LONGEST_FRAME)
        || source[damage.byte_offset..].iter().all(|&b| b == 0)
}

/// Writes `demo` back and says what `compare` makes of it.
fn outcome(demo: &Demo, compare: impl Fn(&[u8]) -> Result<String, String>) -> RoundTrip {
    match demo.write_to_bytes() {
        Err(e) => RoundTrip::Changed(format!("not written: {e}")),
        Ok(written) => match compare(&written) {
            Ok(notes) => RoundTrip::Same(notes),
            Err(why) => RoundTrip::Changed(why),
        },
    }
}

/// The bytes of a `NextSection` frame: type, time, frame.
const NEXT_SECTION: usize = 9;

/// Where a demo's header says its directory starts.
fn directory_offset(demo: &[u8]) -> usize {
    i32::from_le_bytes(demo[540..544].try_into().unwrap()) as usize
}

/// Whether the writer closes `demo`'s last entry with a `NextSection` of its
/// own, which it does for an entry that holds none.
fn writer_closes(demo: &Demo) -> bool {
    let last = demo.directory.entries.last();
    last.is_some_and(|entry| {
        let closes = |f: &Frame| matches!(f.frame_data, FrameData::NextSection);
        !entry.frames.iter().any(closes)
    })
}

/// `written` against an unfinished `source` whose whole frames end at
/// `read_to`: the header but its directory offset, and every frame. The writer
/// adds a directory, and before it a `NextSection` when `closed` says so.
fn assert_same_unfinished(
    written: &[u8],
    source: &[u8],
    read_to: usize,
    closed: bool,
) -> Result<String, String> {
    if written[..540] != source[..540] {
        return Err(format!(
            "header: {:?}",
            first_difference(&written[..540], &source[..540])
        ));
    }
    let directory = directory_offset(written);
    let added = if closed { NEXT_SECTION } else { 0 };
    let (frames, recorded) = (&written[544..directory - added], &source[544..read_to]);
    match first_difference(frames, recorded) {
        Some(at) => Err(format!("frames: {at:?}")),
        None => Ok(format!(
            " (never finished: compared up to its last whole frame, {} bytes before the end)",
            source.len() - read_to
        )),
    }
}

/// Whether an entry's `stored` frame count is the engine's own (`engine`, its
/// network frames) plus command frames that a patch added, of the `commands`
/// it holds. A recording has commands of its own too, which nothing tells
/// apart from the added ones, so any number up to all of them will do.
fn counts_added_commands(stored: i32, engine: i32, commands: usize) -> bool {
    stored
        .checked_sub(engine)
        .and_then(|more| usize::try_from(more).ok())
        .is_some_and(|more| more <= commands)
}

/// `written` against `source` entry by entry, allowing only what
/// [`many_real_recordings_re_encode_byte_for_byte`] allows. `Ok` carries
/// what was allowed, for the listing; `Err` says what differs.
fn assert_same_but_allowed(written: &[u8], source: &[u8], demo: &Demo) -> Result<String, String> {
    let entries = &demo.directory.entries;
    let compare_counts = entries.first().is_none_or(|e| e.frame_count == 0);
    let i32_at = |b: &[u8], at: usize| i32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    if written[..540] != source[..540] {
        return Err(format!(
            "header: {:?}",
            first_difference(&written[..540], &source[..540])
        ));
    }
    let (dir_w, dir_s) = (i32_at(written, 540) as usize, i32_at(source, 540) as usize);
    let count = i32_at(source, dir_s);
    if i32_at(written, dir_w) != count {
        return Err("directory entry count".into());
    }
    let mut notes = String::new();
    let mut next_source_entry = 544;
    for k in 0..count as usize {
        let (ew, es) = (dir_w + 4 + k * 92, dir_s + 4 + k * 92);
        // type, description, flags, CD track, track time; then frames.
        if written[ew..ew + 80] != source[es..es + 80] {
            return Err(format!("directory entry {k}'s fields"));
        }
        let span = |b: &[u8], e: usize| {
            let start = i32_at(b, e + 84) as usize;
            start..start + i32_at(b, e + 88) as usize
        };
        // No bytes between the source's entries go uncompared.
        if span(source, es).start != next_source_entry {
            return Err(format!("bytes before entry {k}'s frames"));
        }
        next_source_entry = span(source, es).end;
        let (w, s) = (&written[span(written, ew)], &source[span(source, es)]);
        if !s.starts_with(w) {
            return Err(format!("entry {k}'s frames: {:?}", first_difference(w, s)));
        }
        if s.len() > w.len() {
            // The written entry ends at its NextSection: type 5, time, frame.
            if w.len() < 9 || w[w.len() - 9] != 5 {
                return Err(format!("entry {k} is cut short, not at a NextSection"));
            }
            notes += &format!(
                " (entry {k}: {} bytes past its NextSection dropped)",
                s.len() - w.len()
            );
        }
        // Last, so a wrong count is never reported for frames that differ.
        let (engine, stored) = (i32_at(written, ew + 80), i32_at(source, es + 80));
        if compare_counts && stored != engine {
            let is_command = |f: &&Frame| matches!(f.frame_data, FrameData::ConsoleCommand(_));
            let commands = entries[k].frames.iter().filter(is_command).count();
            // With a tail dropped, the frames missing from the count could be in it.
            if s.len() != w.len() || !counts_added_commands(stored, engine, commands) {
                return Err(format!(
                    "directory entry {k}'s frame count: {engine} for {stored}, with {commands} command frames in it"
                ));
            }
            notes += &format!(
                " (entry {k}'s count is {} too high, and it holds {commands} command frames)",
                stored - engine
            );
        }
    }
    let end = |dir: usize| dir + 4 + count as usize * 92;
    if next_source_entry != dir_s || written.len() != end(dir_w) || source.len() != end(dir_s) {
        return Err("bytes before or after the directory".into());
    }
    if !compare_counts {
        notes += " (frame counts not compared: an older DoD Studio wrote it)";
    }
    Ok(notes)
}

/// `source` itself when it's a file, else every `.dem` in it when it was
/// named on purpose, else an even spread of six.
fn roundtrip_demos(source: &std::path::Path) -> Vec<std::path::PathBuf> {
    if source.is_file() {
        return vec![source.to_path_buf()];
    }
    let Ok(entries) = std::fs::read_dir(source) else {
        return Vec::new();
    };
    let mut demos: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dem")))
        .collect();
    demos.sort();
    if std::env::var_os("DOD_ROUNDTRIP_DEMO").is_some() || demos.len() <= 6 {
        return demos;
    }
    let step = demos.len() / 6;
    demos.into_iter().step_by(step).take(6).collect()
}

/// [`round_trip`] on copies of `ci_fixture.dem`.
mod outcomes {
    use super::*;
    use crate::fixtures::ci_fixture;

    /// The note of a demo that came back the same.
    fn same(source: &[u8]) -> String {
        match round_trip(source) {
            RoundTrip::Same(notes) => notes,
            other => panic!("not the same: {other:?}"),
        }
    }

    /// What was wrong with a copy of an unfinished recording that isn't what
    /// the writer made of it: `edit` changes the written bytes, given where
    /// their directory starts.
    fn difference_after(edit: impl Fn(&mut Vec<u8>, usize)) -> String {
        let source = unfinished_recording(0);
        let mut written = open_demo_from_bytes(&source)
            .unwrap()
            .write_to_bytes()
            .unwrap();
        let directory = directory_offset(&written);
        edit(&mut written, directory);
        assert_same_unfinished(&written, &source, source.len(), false).unwrap_err()
    }

    /// Where the last network frame but `back` starts in the fixture, where its
    /// message length is, and that length.
    fn network_frame_from_the_end(back: usize) -> (usize, usize, usize) {
        let source = ci_fixture();
        let mut demo = open_demo_from_bytes(&source).unwrap();
        let playback = demo.directory.entries.last_mut().unwrap();
        let (index, _) = playback
            .frames
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, f)| matches!(f.frame_data, FrameData::NetworkMessage(_)))
            .nth(back)
            .unwrap();
        // Written without it and what follows, the demo ends where it starts,
        // but for the closing NextSection the writer adds.
        playback.frames.truncate(index);
        let written = demo.write_to_bytes().unwrap();
        let frame = directory_offset(&written) - NEXT_SECTION;
        let length_at = frame + 9 + 464;
        let length = i32::from_le_bytes(source[length_at..length_at + 4].try_into().unwrap());
        (frame, length_at, length as usize)
    }

    #[test]
    fn a_finished_recording_is_the_same_with_nothing_allowed() {
        assert_eq!(same(&ci_fixture()), "");
    }

    #[test]
    fn a_recording_that_never_finished_is_the_same_up_to_its_last_whole_frame() {
        // Whole; without its closing NextSection; cut off in a client-data frame.
        for (short, left) in [(0, 0), (9, 0), (20, 30)] {
            let notes = same(&unfinished_recording(short));
            assert!(
                notes.contains(&format!(", {left} bytes before")),
                "{short}: {notes}"
            );
        }
    }

    #[test]
    fn a_recording_cut_off_inside_a_message_is_the_same_up_to_that_frame() {
        let (frame, length_at, length) = network_frame_from_the_end(20);
        assert!(length > 10, "a frame with messages: {length}");
        let mut source = ci_fixture();
        source.truncate(length_at + 4 + length / 2);
        source[540..544].fill(0);
        let left = source.len() - frame;
        let notes = same(&source);
        assert!(notes.contains(&format!(", {left} bytes before")), "{notes}");
    }

    #[test]
    fn an_unfinished_recording_with_a_tail_of_zeros_is_the_same_before_them() {
        // A few read as a frame that breaks, many as a copy that stopped.
        for zeros in [100, 200_000] {
            let mut source = unfinished_recording(0);
            source.resize(source.len() + zeros, 0);
            assert!(same(&source).contains("compared up to"), "{zeros}");
        }
    }

    /// Where the fixture's playback starts.
    fn playback_offset() -> usize {
        let demo = open_demo_from_bytes(&ci_fixture()).unwrap();
        demo.directory.entries.last().unwrap().frame_offset as usize
    }

    #[test]
    fn a_recording_that_ends_with_its_loading_entry_is_the_same() {
        // And one cut off in the first playback frame.
        for left in [0, 5] {
            let mut source = unfinished_recording(0);
            source.truncate(playback_offset() + left);
            assert!(
                same(&source).contains(&format!(", {left} bytes before")),
                "{left}"
            );
        }
    }

    /// `ktps8w7-warchyld_over_harr_h1.dem`'s LOADING has two; unfinished, the
    /// second is read as the playback's.
    #[test]
    fn an_unfinished_recording_with_a_second_next_section_is_the_same() {
        let playback = playback_offset();
        let mut source = unfinished_recording(20);
        let next_section = source[playback - NEXT_SECTION..playback].to_vec();
        source.splice(playback..playback, next_section);
        assert!(same(&source).contains("compared up to"));
    }

    #[test]
    fn an_unfinished_recording_with_a_wild_sound_length_is_unreadable() {
        let source = unfinished_recording(0);
        let mut demo = open_demo_from_bytes(&source).unwrap();
        let playback = demo.directory.entries.last_mut().unwrap();
        let is_sound = |f: &Frame| matches!(f.frame_data, FrameData::Sound(_));
        let index = playback.frames.iter().position(is_sound).unwrap();
        playback.frames.truncate(index);
        let sound = directory_offset(&demo.write_to_bytes().unwrap()) - NEXT_SECTION;
        // The frame's header and its channel, then the length.
        let length_at = sound + 9 + 4;
        let mut damaged = source.clone();
        damaged[length_at + 3] ^= 0x40;
        assert!(source.len() - sound > 1_000_000, "well before the end");
        let RoundTrip::Unreadable(why) = round_trip(&damaged) else {
            panic!("the rest of the file was taken for a cut-off frame");
        };
        assert!(why.contains("the file ends partway"), "{why}");
    }

    #[test]
    fn an_unfinished_recording_with_a_damaged_message_is_unreadable() {
        let (_, length_at, _) = network_frame_from_the_end(200);
        let mut source = unfinished_recording(0);
        source[length_at..length_at + 4].copy_from_slice(&8_388_709i32.to_le_bytes());
        let RoundTrip::Unreadable(why) = round_trip(&source) else {
            panic!("a wild length was read");
        };
        assert!(why.contains("too long"), "{why}");
    }

    #[test]
    fn a_demo_that_does_not_parse_is_unreadable() {
        let mut source = ci_fixture();
        source[540..544].copy_from_slice(&i32::MAX.to_le_bytes());
        assert!(matches!(round_trip(&source), RoundTrip::Unreadable(_)));
    }

    /// The fixture as DoD Studio's patcher leaves a demo: `added` commands
    /// after the playback's first frame, and `more` on top of its frame count.
    fn patched(added: usize, more: i32) -> Vec<u8> {
        let mut demo = open_demo_from_bytes(&ci_fixture()).unwrap();
        let playback = demo.directory.entries.last_mut().unwrap();
        let is_command = |f: &Frame| matches!(f.frame_data, FrameData::ConsoleCommand(_));
        let at = playback.frames.iter().position(is_command).unwrap();
        let command = playback.frames[at].clone();
        // Only the added ones, so how many there are is known.
        playback.frames.retain(|f| !is_command(f));
        playback
            .frames
            .splice(1..1, std::iter::repeat_n(command, added));
        let mut bytes = demo.write_to_bytes().unwrap();
        let count_at = directory_offset(&bytes) + 4 + 92 + 80;
        let count = i32::from_le_bytes(bytes[count_at..count_at + 4].try_into().unwrap());
        bytes[count_at..count_at + 4].copy_from_slice(&(count + more).to_le_bytes());
        bytes
    }

    #[test]
    fn a_count_that_includes_added_commands_is_the_same() {
        assert_eq!(same(&patched(6, 0)), "");
        for more in [1, 6] {
            let notes = same(&patched(6, more));
            assert!(
                notes.contains(&format!("is {more} too high, and it holds 6 command")),
                "{notes}"
            );
        }
    }

    #[test]
    fn any_other_wrong_count_is_a_difference() {
        for (added, more) in [(6, 7), (6, -1), (0, 1), (6, -20_000)] {
            let source = patched(added, more);
            let RoundTrip::Changed(why) = round_trip(&source) else {
                panic!("{more} more with {added} commands was allowed");
            };
            assert!(
                why.starts_with("directory entry 1's frame count:")
                    && why.contains(&format!("with {added} command frames")),
                "{why}"
            );
        }
    }

    #[test]
    fn an_allowed_count_does_not_hide_a_changed_frame() {
        let source = patched(6, 6);
        let demo = open_demo_from_bytes(&source).unwrap();
        let mut written = demo.write_to_bytes().unwrap();
        let directory = directory_offset(&written);
        written[directory - 30] ^= 1;
        let why = assert_same_but_allowed(&written, &source, &demo).unwrap_err();
        assert!(why.starts_with("entry 1's frames:"), "{why}");
    }

    /// A second `NextSection` ends the playback: its bytes aren't read, so a
    /// count that is too high may mean frames that weren't read either.
    #[test]
    fn a_count_too_high_with_a_tail_dropped_is_a_difference() {
        let with_tail = |more| {
            let mut source = patched(6, more);
            let directory = directory_offset(&source);
            let tail = source[directory - NEXT_SECTION..directory].to_vec();
            source.splice(directory..directory, tail);
            let moved = directory + NEXT_SECTION;
            source[540..544].copy_from_slice(&(moved as i32).to_le_bytes());
            let length_at = moved + 4 + 92 + 88;
            let length = i32::from_le_bytes(source[length_at..length_at + 4].try_into().unwrap());
            let longer = length + NEXT_SECTION as i32;
            source[length_at..length_at + 4].copy_from_slice(&longer.to_le_bytes());
            round_trip(&source)
        };
        assert!(matches!(with_tail(0), RoundTrip::Same(_)));
        assert!(matches!(with_tail(6), RoundTrip::Changed(_)));
    }

    #[test]
    fn a_changed_frame_is_a_difference() {
        let why = difference_after(|written, directory| written[directory - 30] ^= 1);
        assert!(why.starts_with("frames:"), "{why}");
    }

    #[test]
    fn a_changed_closing_next_section_is_a_difference() {
        let why = difference_after(|written, directory| written[directory - 5] ^= 1);
        assert!(why.starts_with("frames:"), "{why}");
    }

    #[test]
    fn whole_frames_missing_at_the_end_are_a_difference() {
        let (frame, ..) = network_frame_from_the_end(5);
        let why = difference_after(|written, directory| {
            written.drain(frame..directory);
            written[540..544].copy_from_slice(&(frame as i32).to_le_bytes());
        });
        assert!(why.starts_with("frames:"), "{why}");
    }

    #[test]
    fn a_few_damaged_demos_pass_and_a_broken_parser_does_not() {
        assert!(!too_many_skipped(498, 4), "a few in a large folder");
        assert!(!too_many_skipped(3, 1), "one odd file in a small folder");
        assert!(too_many_skipped(498, 10));
        assert!(too_many_skipped(3, 2));
        assert!(too_many_skipped(1, 1), "nothing was compared");
    }
}
