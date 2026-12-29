use super::*;
use crate::demo_split::{Keep, SplitDone, demo_segments, split_file_cancellable, split_name};
use crate::test_support::{ci_fixture, demo_in_own_folder, two_map_demo};

fn split(demo: &Path, keep: Keep) -> Result<SplitDone, String> {
    split_file_cancellable(demo, keep, &[], &mut |_| {}, &|| false)
}

fn modified(path: impl AsRef<Path>) -> SystemTime {
    std::fs::metadata(path).unwrap().modified().unwrap()
}

/// `second` seconds of a second map, in directory entries of its own after
/// the first recording's: its signon, then its playback, as `appenddemo`
/// joins two recordings.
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
