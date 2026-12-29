use super::*;
use crate::demo_split::{Keep, SplitDone, demo_segments, split_file_cancellable, split_name};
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
    // Where the map's length has its signon in it.
    assert!(could_be_piece(280.0, 300.0, 1) && could_be_piece(300.5, 300.0, 1));
    assert!(!could_be_piece(200.0, 300.0, 1) && !could_be_piece(320.0, 300.0, 1));
    assert!(could_be_piece(299.5, 300.0, 0) && !could_be_piece(280.0, 300.0, 0));
}

/// A piece can have the name, size and date of one deleted before, so the
/// analyzer mustn't take the old one's analysis for it.
#[test]
fn a_piece_written_again_forgets_the_old_analysis() {
    let (_dir, path) = demo_in_own_folder("split_check_forgets", &two_map_demo(20.0, false));
    let piece = split(&path, Keep::These(&[0])).unwrap().written[0]
        .path
        .clone();
    let entry = crate::analyzer_cache_path(Path::new(&piece)).unwrap();
    std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
    std::fs::write(&entry, b"old").unwrap();
    std::fs::remove_file(&piece).unwrap();
    let again = split(&path, Keep::These(&[0])).unwrap();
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
    assert_eq!(modified(&done.written[1].path), recorded);
    let before = recorded
        .duration_since(modified(&done.written[0].path))
        .unwrap()
        .as_secs_f32();
    let segs = demo_segments(&path).unwrap();
    assert!((before - segs[1].seconds()).abs() < 1.0, "{before}");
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
