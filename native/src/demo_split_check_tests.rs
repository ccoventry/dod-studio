use super::*;
use crate::demo_split::{demo_segments, split_name};
use crate::demo_split_run::{Keep, SplitDone, split_file_cancellable, split_file_report};
use crate::test_support::{ci_fixture, demo_in_own_folder, two_map_demo};

fn split(demo: &Path, keep: Keep) -> Result<SplitDone, String> {
    split_file_cancellable(demo, keep, &[], &mut |_| {}, &|| false)
}

fn modified(path: impl AsRef<Path>) -> SystemTime {
    std::fs::metadata(path).unwrap().modified().unwrap()
}

/// The CI fixture recorded twice into one file, the second time in directory
/// entries of its own after the first's: its signon, then its playback, as
/// `appenddemo` joins two recordings.
fn joined_demo() -> Vec<u8> {
    let bytes = ci_fixture();
    let mut demo = dem::open_demo_from_bytes(&bytes).unwrap();
    let entries = &mut demo.directory.entries;
    entries.extend(entries.clone());
    demo.write_to_bytes_reusing_source_cancellable(&bytes, &|| false)
        .unwrap()
        .unwrap()
}

/// Both pieces hold every frame and every network message of their map.
#[test]
fn the_pieces_hold_what_the_demo_does() {
    let bytes = two_map_demo(30.0, false);
    let source = dem::open_demo_from_bytes(&bytes).unwrap();
    let (_dir, path) = demo_in_own_folder("split_check_whole", &bytes);
    let done = split(&path, Keep::These(&[0, 1])).unwrap();
    for (index, written) in done.written.iter().enumerate() {
        let bytes_out = std::fs::read(&written.path).unwrap();
        let piece = dem::open_demo_from_bytes(&bytes_out).unwrap();
        let had = content_of_map(&source, &bytes, index).unwrap();
        assert!(had.frames > 100, "{had:?}");
        assert_eq!(content_of_map(&piece, &bytes_out, 0), Some(had));
    }
    assert_eq!(content_of_map(&source, &bytes, 2), None);
}

/// One changed byte in one message is another content, and so is one frame
/// less.
#[test]
fn a_lost_frame_or_a_changed_message_shows() {
    let mut bytes = ci_fixture();
    let mut demo = dem::open_demo_from_bytes(&bytes).unwrap();
    let whole = content_of_map(&demo, &bytes, 0).unwrap();
    let frames = &mut demo.directory.entries[1].frames;
    let at = frames.len() / 2;
    let lost = frames.remove(at);
    assert_ne!(content_of_map(&demo, &bytes, 0), Some(whole));
    demo.directory.entries[1].frames.insert(at, lost);
    assert_eq!(content_of_map(&demo, &bytes, 0), Some(whole));
    let span = demo.directory.entries[1]
        .frames
        .iter()
        .filter_map(|f| match &f.frame_data {
            FrameData::NetworkMessage(n) => n.1.source_span.clone(),
            _ => None,
        })
        .find(|s| !s.is_empty())
        .unwrap();
    bytes[span.start] ^= 1;
    assert_ne!(content_of_map(&demo, &bytes, 0), Some(whole));
}

/// A demo joined from two recordings has the second map's playback in an
/// entry a split doesn't read: its piece came out 0 s long and was called
/// written.
#[test]
fn a_map_recorded_in_two_parts_is_not_saved_in_half() {
    let bytes = joined_demo();
    let source = dem::open_demo_from_bytes(&bytes).unwrap();
    let maps = crate::demo_split::segments(&source).len();
    assert!(maps >= 2, "{maps}");
    let (dir, path) = demo_in_own_folder("split_check_joined", &bytes);
    let err = split(&path, Keep::These(&[maps - 1])).unwrap_err();
    assert!(err.contains("could not be cut out whole"), "{err}");
    let files = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(files, 1, "only the demo");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    // Its row says so, and the other map is written all the same (#876).
    let all: Vec<usize> = (0..maps).collect();
    let done = split_file_report(&path, Keep::These(&all), &[], &mut |_| {}, &|| false).unwrap();
    let failed: Vec<usize> = done.failed.iter().map(|f| f.index).collect();
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!((written, failed), (vec![0], vec![maps - 1]), "{done:?}");
}

/// A whole recording of the same map under the second map's name isn't its
/// piece: the map is written beside it, and the next split finds it there.
#[test]
fn another_recording_with_a_pieces_name_is_not_the_piece() {
    let (_dir, path) = demo_in_own_folder("split_check_other", &two_map_demo(f32::MAX, false));
    let segs = demo_segments(&path).unwrap();
    let name = path.with_file_name(format!("{}.dem", split_name("two", &segs, &segs[1])));
    let other_two = two_map_demo(20.0, false);
    let (_other_dir, other) = demo_in_own_folder("split_check_other_from", &other_two);
    let short = split(&other, Keep::These(&[1])).unwrap();
    std::fs::copy(&short.written[0].path, &name).unwrap();
    let kept = std::fs::read(&name).unwrap();
    let done = split(&path, Keep::AtLeast(60.0)).unwrap();
    assert!(done.already.is_empty(), "{:?}", done.already);
    assert!(done.written[1].path.ends_with(" (2).dem"), "{done:?}");
    assert_eq!(std::fs::read(&name).unwrap(), kept);
    let again = split(&path, Keep::AtLeast(60.0)).unwrap();
    assert!(again.written.is_empty(), "{:?}", again.written);
    assert_eq!(again.already.len(), 2);
    assert!(again.already[1].path.ends_with(" (2).dem"), "{again:?}");
}

/// A recording that stopped long after its last frame (the connection lost)
/// closes late, which its piece doesn't: it is known again all the same, not
/// written once more by each split.
#[test]
fn a_piece_is_known_again_when_the_demo_closed_late() {
    let bytes = two_map_demo(f32::MAX, false);
    let mut demo = dem::open_demo_from_bytes(&bytes).unwrap();
    demo.directory.entries[1].frames.last_mut().unwrap().time += 70.0;
    let late = demo
        .write_to_bytes_reusing_source_cancellable(&bytes, &|| false)
        .unwrap()
        .unwrap();
    assert_split_once("split_check_late", &late, &[0, 1]);
}

/// The first map of a joined demo ends in the entry before the one the next
/// starts in, whose frames are on another clock.
#[test]
fn a_joined_demos_first_map_is_not_written_twice() {
    let bytes = joined_demo();
    let mut demo = dem::open_demo_from_bytes(&bytes).unwrap();
    // The first recording closed late, and its piece keeps that entry whole.
    let first = &mut demo.directory.entries[1];
    let closing = first.frames.last_mut().unwrap();
    closing.time += 5.0;
    first.track_time = closing.time;
    // Another server's clock: past the first recording's.
    for frame in &mut demo.directory.entries[2].frames {
        frame.time += 900.0;
    }
    let joined = demo
        .write_to_bytes_reusing_source_cancellable(&bytes, &|| false)
        .unwrap()
        .unwrap();
    let (_dir, path) = demo_in_own_folder("split_check_joined_twice", &joined);
    let demo = dem::open_demo_from_bytes(&std::fs::read(&path).unwrap()).unwrap();
    let written = split(&path, Keep::These(&[0])).unwrap();
    let expected = piece_seconds(&demo, 0).unwrap();
    assert!(
        is_piece_length(written.written[0].seconds, expected),
        "{expected}"
    );
    let listed = crate::demo_split_status::map_lengths(&path).unwrap();
    assert!(listed.split_files[0].is_some(), "{listed:?}");
}

/// HLAE's demo tools add a directory entry with no frames of the demo's: the
/// check doesn't miss them in the piece.
#[test]
fn a_demo_with_hlaes_extra_entry_still_splits() {
    let bytes = two_map_demo(f32::MAX, false);
    let mut demo = dem::open_demo_from_bytes(&bytes).unwrap();
    let mut extra = demo.directory.entries[1].clone();
    extra.type_ = 2;
    extra.frames.truncate(3);
    extra
        .frames
        .push(demo.directory.entries[1].frames.last().unwrap().clone());
    demo.directory.entries.push(extra);
    let rewritten = demo
        .write_to_bytes_reusing_source_cancellable(&bytes, &|| false)
        .unwrap()
        .unwrap();
    assert_split_once("split_check_hlae", &rewritten, &[0, 1]);
}

/// Splits the demo in `bytes` twice: the first time writes `maps`, the second
/// finds them all.
fn assert_split_once(name: &str, bytes: &[u8], maps: &[usize]) {
    let (_dir, path) = demo_in_own_folder(name, bytes);
    let first = split(&path, Keep::AtLeast(60.0)).unwrap();
    let written: Vec<usize> = first.written.iter().map(|w| w.index).collect();
    assert_eq!(written, maps);
    let again = split(&path, Keep::AtLeast(60.0)).unwrap();
    assert!(again.written.is_empty(), "{:?}", again.written);
    let already: Vec<usize> = again.already.iter().map(|w| w.index).collect();
    assert_eq!(already, maps);
    // The list and the queue know them too.
    let listed = crate::demo_split_status::map_lengths(&path).unwrap();
    assert!(listed.split_files.iter().all(Option::is_some), "{listed:?}");
    let maps: Vec<String> = listed.segments.into_iter().map(|s| s.map).collect();
    let status = crate::demo_split_status::split_status(&path, &maps, 60.0).unwrap();
    assert!(status.split, "{status:?}");
}

/// An older build's piece can close a frame or two off its map's length.
#[test]
fn a_piece_a_frame_off_is_still_the_piece() {
    assert!(is_piece_length(300.4, 300.0) && is_piece_length(299.6, 300.0));
    assert!(!is_piece_length(302.0, 300.0) && !is_piece_length(20.0, 300.0));
}

/// A piece can have the name, size and date (to the second) of one deleted
/// before. The analyzer mustn't take the old one's analysis for it, nor a scan
/// what the old one held (`whole_files`), so its time is another one.
#[test]
fn a_piece_written_again_forgets_the_old_analysis() {
    let (_dir, path) = demo_in_own_folder("split_check_forgets", &two_map_demo(20.0, false));
    let piece = split(&path, Keep::These(&[0])).unwrap().written[0]
        .path
        .clone();
    let entry = crate::analyzer_cache_path(Path::new(&piece)).unwrap();
    std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
    std::fs::write(&entry, b"old").unwrap();
    let before = modified(&piece);
    std::fs::remove_file(&piece).unwrap();
    let again = split(&path, Keep::These(&[0])).unwrap();
    assert_ne!(modified(&piece), before);
    assert_eq!(again.written[0].path, piece);
    assert!(!entry.exists());
}

/// The last piece ends when the demo did, and the first as much earlier as
/// the second map is long, so Rename Demos names both by the right day.
#[test]
fn a_piece_is_dated_when_its_map_was_recorded() {
    let (_dir, path) = demo_in_own_folder("split_check_dates", &two_map_demo(f32::MAX, false));
    let recorded = SystemTime::UNIX_EPOCH + Duration::from_secs(1_100_000_000);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(recorded)
        .unwrap();
    let done = split(&path, Keep::These(&[0, 1])).unwrap();
    let last = modified(&done.written[1].path);
    let after = last.duration_since(recorded).unwrap();
    assert!(after < Duration::from_secs(1), "{after:?}");
    let before = last
        .duration_since(modified(&done.written[0].path))
        .unwrap()
        .as_secs_f32();
    let segs = demo_segments(&path).unwrap();
    assert!((before - segs[1].seconds()).abs() < 2.0, "{before}");
    assert_eq!(modified(&path), recorded, "the demo keeps its own");
}

/// A frame stamped far ahead by old damage dates nothing decades back.
#[test]
fn a_time_far_ahead_does_not_date_a_piece() {
    let seg = |index, start_seconds, end_seconds| MapSegment {
        index,
        map: String::new(),
        map_checksum: 0,
        start_seconds,
        end_seconds,
        frames: 0,
    };
    let recorded = SystemTime::UNIX_EPOCH + Duration::from_secs(1_100_000_000);
    let segs = [seg(0, 0.0, 600.0), seg(1, 600.0, 900.0)];
    let earlier = recorded - Duration::from_secs(300);
    assert_eq!(map_ended(recorded, &segs, 0), Some(earlier));
    assert_eq!(map_ended(recorded, &segs, 1), Some(recorded));
    for end in [1.0e9, f32::INFINITY, f32::NAN, 0.0] {
        let segs = [seg(0, 0.0, 600.0), seg(1, 600.0, end)];
        assert_eq!(map_ended(recorded, &segs, 0), Some(recorded), "{end}");
    }
}

/// Every demo in `DOD_SPLIT_DEMOS` (a folder, its subfolders too), or the PRE
/// install's `dod` folder, read only: each map of a multi-map demo, cut out in
/// memory, holds what the demo has of it. Prints how many demos the damage
/// check calls whole that the parser can't read, which Find Damaged Demos
/// doesn't list.
#[test]
#[ignore = "needs real demos (DOD_SPLIT_DEMOS or the PRE install)"]
fn real_demos_split_whole() {
    let folder = std::env::var_os("DOD_SPLIT_DEMOS").map(std::path::PathBuf::from).unwrap_or_else(|| {
        std::path::PathBuf::from(
            r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life - PRE-Anniversary for Movies\dod",
        )
    });
    let demos = crate::sys::folder_walk::Walker::new().demos(&folder);
    assert!(!demos.is_empty(), "no demo in {}", folder.display());
    let (mut damaged, mut unlisted, mut multi, mut pieces) = (0, 0, 0, 0);
    let mut wrong = Vec::new();
    for path in &demos {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let hole = analysis::repair::find_first_hole(&bytes).is_some();
        damaged += usize::from(hole);
        let Ok(demo) = dem::open_demo_from_bytes(&bytes) else {
            if !hole {
                unlisted += 1;
                eprintln!("called whole, does not read: {}", path.display());
            }
            continue;
        };
        let maps = crate::demo_split::segments(&demo).len();
        multi += usize::from(maps > 1);
        for index in (0..maps).filter(|_| maps > 1) {
            let cut = crate::demo_split::extract(&demo, index, &|_| None).and_then(|part| {
                part.write_to_bytes_reusing_source_cancellable(&bytes, &|| false)
                    .ok()?
            });
            let has = cut.and_then(|out| {
                let back = dem::open_demo_from_bytes(&out).ok()?;
                content_of_map(&back, &out, 0)
            });
            let had = content_of_map(&demo, &bytes, index);
            pieces += 1;
            if has != had {
                wrong.push(format!(
                    "{} map {}: {has:?} of {had:?}",
                    path.display(),
                    index + 1
                ));
            }
        }
    }
    eprintln!(
        "{} demos, {damaged} damaged, {unlisted} called whole that do not read, {multi} with more than one map, {pieces} maps cut out",
        demos.len()
    );
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A piece's label tells it from what else can have its name: a piece of the
/// same map split off while the demo was still being written, and the
/// player's own recording of another map.
#[test]
fn a_file_with_a_pieces_name_is_told_by_its_map_and_its_whole_length() {
    let bytes = two_map_demo(200.0, false);
    let (_dir, path) = demo_in_own_folder("split_label", &bytes);
    let done = split(&path, Keep::AtLeast(60.0)).unwrap();
    let listed = crate::demo_split_status::map_lengths(&path).unwrap();
    assert!(listed.split_files.iter().all(Option::is_some), "{listed:?}");
    let label = piece_label(Path::new(&done.written[1].path)).unwrap();
    assert!(label.is_of(&done.written[1].map) && !label.is_of("dod_other"));
    // The signon it holds apart counts, and nothing else makes up for a
    // piece that is short.
    let slow = PieceLabel {
        map: String::new(),
        plays: Some(170.0),
        signon: Some(30.0),
        bytes: 5_000_000,
    };
    let long = |label: &PieceLabel, seconds, index| {
        let stretch = Stretch {
            seconds,
            bytes: Some(4_000_000),
        };
        label.is_as_long(stretch, index)
    };
    assert!(slow.is_of("dod_anzio"));
    assert!(long(&slow, 200.0, 1) && !long(&slow, 200.0, 0));
    assert!(!long(&slow, 205.0, 1) && !long(&slow, 195.0, 1));
    let unsaid = PieceLabel {
        plays: None,
        ..slow
    };
    assert!(long(&unsaid, 5.0, 0));

    let second = Path::new(&done.written[1].path);
    let short = two_map_demo(164.0, false);
    let (_other, short_demo) = demo_in_own_folder("split_label_short", &short);
    let short_done = split(&short_demo, Keep::AtLeast(60.0)).unwrap();
    let maps: Vec<String> = listed.segments.iter().map(|s| s.map.clone()).collect();
    let is_split = || {
        let status = crate::demo_split_status::split_status(&path, &maps, 60.0);
        status.unwrap().split
    };
    assert!(is_split());
    std::fs::copy(&short_done.written[1].path, second).unwrap();
    assert!(!is_split(), "a piece 36 s short");
    // Another map's, as long as the piece.
    let mut other = std::fs::read(&short_done.written[1].path).unwrap();
    other[16..276].fill(0);
    other[16..25].copy_from_slice(b"dod_flash");
    std::fs::write(second, other).unwrap();
    assert!(!is_split(), "another map's");
    assert_eq!(
        crate::demo_maps_scan::whole_split_files(&path, &maps)[1],
        None
    );
}

/// The server took a few seconds between loading the second map and its first
/// frame of play, which is in neither of the piece's times: the list offered
/// the map again, and a split wrote it twice.
#[test]
fn a_piece_of_a_map_that_paused_after_loading_is_still_the_piece() {
    let bytes = two_map_demo(f32::MAX, false);
    let mut demo = dem::open_demo_from_bytes(&bytes).unwrap();
    let (entry, first) = starts(&demo)[1];
    let start = demo.directory.entries[entry].frames[first].time;
    for frame in &mut demo.directory.entries[entry].frames[first..] {
        if frame.time > start + 0.5 {
            frame.time += 4.0;
        }
    }
    let paused = demo
        .write_to_bytes_reusing_source_cancellable(&bytes, &|| false)
        .unwrap()
        .unwrap();
    assert_split_once("split_check_paused", &paused, &[0, 1]);
}

/// The game crashed while recording, so the demo has no directory, and bytes
/// of it went bad since: the maps were written up to the damage, and the demo
/// was called split.
#[test]
fn a_damaged_demo_without_a_directory_is_repaired_first() {
    let mut bytes = two_map_demo(200.0, false);
    let directory = dod::le::u32_at(&bytes, crate::patch::DIRECTORY_OFFSET_POS).unwrap();
    bytes.truncate(directory as usize - 9);
    bytes[crate::patch::DIRECTORY_OFFSET_POS..][..4].fill(0);
    // Cut off in its last frame too, as a crash leaves it.
    bytes.truncate(bytes.len() - 3);
    let demo = dem::open_demo_from_bytes(&bytes).unwrap();
    assert_eq!(refuse_damage_taken_for_the_end(&demo, &bytes), Ok(()));
    // The message of a packet in the second map.
    let last = &demo.directory.entries[1].frames;
    let packet = |f: &&Frame| matches!(f.frame_data, FrameData::NetworkMessage(_));
    let spans: Vec<std::ops::Range<usize>> = last[last.len() * 4 / 5..]
        .iter()
        .filter(packet)
        .filter_map(|f| match &f.frame_data {
            FrameData::NetworkMessage(n) => n.1.source_span.clone(),
            _ => None,
        })
        .filter(|span| span.len() > 40)
        .collect();
    let whole = bytes.clone();
    bytes[spans[0].clone()].fill(0xEE);
    let (dir, path) = demo_in_own_folder("split_crashed_damaged", &bytes);
    for refused in [
        split(&path, Keep::AtLeast(60.0)).map(|_| ()),
        crate::demo_split_status::map_lengths(&path).map(|_| ()),
        demo_segments(&path).map(|_| ()),
    ] {
        let why = refused.unwrap_err();
        assert!(why.contains("epair"), "{why}");
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    // A gap, whose frames stop reading.
    bytes = whole.clone();
    let gap = bytes.len() / 4;
    bytes[gap..gap + 8192].fill(0xEE);
    std::fs::write(&path, &bytes).unwrap();
    assert!(split(&path, Keep::AtLeast(60.0)).is_err());
    // The directory is there and its address isn't: the frames read on into
    // it, so the address goes first, and nothing is damaged at 0:00.
    let mut no_address = two_map_demo(200.0, false);
    no_address[crate::patch::DIRECTORY_OFFSET_POS..][..4].fill(0);
    let demo = dem::open_demo_from_bytes(&no_address).unwrap();
    let why = refuse_damage_taken_for_the_end(&demo, &no_address).unwrap_err();
    assert!(!why.contains(" 0:00"), "{why}");
    // Cut off right behind the recording, it is all there.
    no_address.truncate(directory as usize);
    let demo = dem::open_demo_from_bytes(&no_address).unwrap();
    assert_eq!(refuse_damage_taken_for_the_end(&demo, &no_address), Ok(()));
    // A byte short of the frame that closes it, or a few past it: a crash.
    let mut crashed = two_map_demo(200.0, false);
    crashed[crate::patch::DIRECTORY_OFFSET_POS..][..4].fill(0);
    for length in [directory as usize - 1, directory as usize + 5] {
        let crashed = &crashed[..length];
        let demo = dem::open_demo_from_bytes(crashed).unwrap();
        assert_eq!(refuse_damage_taken_for_the_end(&demo, crashed), Ok(()));
    }
    // Part of a directory behind it reads as a frame at 0 s, which made the
    // last map 0:00 long.
    let mut damaged_entry = two_map_demo(200.0, false);
    damaged_entry[crate::patch::DIRECTORY_OFFSET_POS..][..4].fill(0);
    damaged_entry[directory as usize + 92..][..8].fill(0xEE);
    let cut = &damaged_entry[..directory as usize + 100];
    for rest in [&damaged_entry[..], cut, &cut[..directory as usize + 9]] {
        let demo = dem::open_demo_from_bytes(rest).unwrap();
        assert!(refuse_damage_taken_for_the_end(&demo, rest).is_err());
    }
    // Undamaged, it splits as far as it was recorded.
    std::fs::write(&path, &whole).unwrap();
    assert_eq!(split(&path, Keep::AtLeast(60.0)).unwrap().written.len(), 2);
}
