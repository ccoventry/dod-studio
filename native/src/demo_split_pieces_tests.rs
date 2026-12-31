use super::*;
use crate::demo_split::{demo_segments, old_split_name_at};
use crate::demo_split_run::{
    Keep, Recycle, SplitDone, split_file_cancellable, split_file_recycling,
};
use crate::patch::protocol47::PART_FILE_TRIES;
use crate::test_support::{Scratch, demo_in_own_folder, two_map_demo};

/// The first map's piece of `demo`, written by a split of that map alone,
/// as an older build's split left it: (its path, its bytes).
fn first_map_piece(demo: &std::path::Path) -> (std::path::PathBuf, Vec<u8>) {
    let done =
        split_file_cancellable(demo, Keep::These(&[0]), &[], &mut |_| {}, &|| false).unwrap();
    let path = std::path::PathBuf::from(&done.written[0].path);
    let bytes = std::fs::read(&path).unwrap();
    (path, bytes)
}

/// [`Keep::AtLeast`] a minute, with `recycle` for the Recycle Bin.
fn split_recycling(demo: &std::path::Path, recycle: &Recycle) -> SplitDone {
    split_file_recycling(
        demo,
        Keep::AtLeast(60.0),
        &[],
        &mut |_| {},
        &|| false,
        recycle,
    )
    .unwrap()
}

/// A Recycle Bin that takes the file.
fn delete(path: &std::path::Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|e| e.to_string())
}

/// A Recycle Bin nothing should be sent to.
fn never(path: &std::path::Path) -> Result<(), String> {
    panic!("sent to the Recycle Bin: {}", path.display())
}

/// Leaves no name free for a part file of `piece`, so writing it fails.
fn take_every_part_name(piece: &std::path::Path) {
    for n in 0..PART_FILE_TRIES {
        let mut part = piece.as_os_str().to_owned();
        part.push(format!(".{}-{n}.part", std::process::id()));
        std::fs::write(&part, b"").unwrap();
    }
}

/// The names in `demo`'s folder, itself included, in order.
fn files_beside(demo: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(demo.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    names
}

/// A demo an older build split into its first map only (a repaired copy
/// whose last map read 0 s, #2368): Split now writes only the map whose
/// piece is missing, and names the one already there, so the folder never
/// gets `name (2).dem`, a second copy of the first map.
#[test]
fn a_split_writes_only_the_maps_whose_piece_is_missing() {
    let (dir, demo) =
        demo_in_own_folder("split_two_maps_one_there", &two_map_demo(f32::MAX, false));
    let segs = demo_segments(&demo).unwrap();
    let first = dir
        .path()
        .join(format!("{}.dem", split_name("two", &segs, &segs[0])));
    let (piece, piece_bytes) = first_map_piece(&demo);
    assert_eq!(piece, first);
    let done =
        split_file_cancellable(&demo, Keep::AtLeast(60.0), &[], &mut |_| {}, &|| false).unwrap();
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [1], "{done:?}");
    let [there] = &done.already[..] else {
        panic!("{:?}", done.already);
    };
    assert_eq!(there.index, 0);
    assert_eq!(std::path::Path::new(&there.path), first);
    assert!(done.left_out.is_empty(), "{:?}", done.left_out);
    assert_eq!(
        std::fs::read(&first).unwrap(),
        piece_bytes,
        "left as it was"
    );
    let files: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(files.len(), 3, "{files:?}");
    assert!(!files.iter().any(|f| f.contains("(2)")), "{files:?}");
}

/// A file under the first map's name that is only the first half of its
/// piece (a split that failed while writing it) isn't taken as the piece:
/// both maps are written (#2368).
#[test]
fn a_piece_that_does_not_read_as_its_map_is_written_again() {
    let (_dir, demo) =
        demo_in_own_folder("split_two_maps_half_there", &two_map_demo(f32::MAX, false));
    let (piece, bytes) = first_map_piece(&demo);
    std::fs::write(&piece, &bytes[..bytes.len() / 2]).unwrap();
    let done = split_recycling(&demo, &delete);
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0, 1], "{done:?}");
    assert!(done.already.is_empty(), "{:?}", done.already);
    // It took the cut-short file's name, so the next split finds it whole
    // rather than writing a `(2)`, then a `(3)`.
    let broken = CutShort {
        path: piece.to_string_lossy().to_string(),
        kept: None,
    };
    assert_eq!(done.cut_short, [broken]);
    assert_eq!(std::path::Path::new(&done.written[0].path), piece);
    assert_eq!(std::fs::read(&piece).unwrap(), bytes);
    let again = split_recycling(&demo, &never);
    let already: Vec<usize> = again.already.iter().map(|w| w.index).collect();
    assert_eq!(already, [0, 1], "{again:?}");
    assert!(again.written.is_empty() && again.cut_short.is_empty());
    assert_eq!(files_beside(&demo).len(), 3, "the demo and two pieces");
}

/// A cut-short file the Recycle Bin refuses stays, with why, and its map is
/// written beside it (#2368).
#[test]
fn a_cut_short_piece_the_recycle_bin_refuses_stays_and_says_why() {
    let (_dir, demo) = demo_in_own_folder("split_two_maps_no_bin", &two_map_demo(f32::MAX, false));
    let (piece, bytes) = first_map_piece(&demo);
    std::fs::write(&piece, &bytes[..bytes.len() / 2]).unwrap();
    let done = split_recycling(&demo, &|_| Err("in use".to_string()));
    assert_eq!(done.cut_short[0].kept.as_deref(), Some("in use"));
    assert!(done.written[0].path.ends_with(" (2).dem"), "{done:?}");
    assert_eq!(
        std::fs::metadata(&piece).unwrap().len(),
        bytes.len() as u64 / 2
    );
}

/// A demo whose last map's piece an older build left cut short is not split,
/// so Split is offered; the split that writes it again settles it, also when
/// the Recycle Bin refuses the cut-short file (part of #2273).
#[test]
fn a_demo_whose_last_piece_is_cut_short_is_split_only_once_it_is_whole() {
    let (_dir, demo) = demo_in_own_folder("split_two_maps_status", &two_map_demo(f32::MAX, false));
    let maps: Vec<String> = demo_segments(&demo)
        .unwrap()
        .into_iter()
        .map(|s| s.map)
        .collect();
    let status = || crate::demo_split_status::split_status(&demo, &maps, 60.0).unwrap();
    let last = std::path::PathBuf::from(&split_recycling(&demo, &never).written[1].path);
    assert!(status().split);
    let bytes = std::fs::read(&last).unwrap();
    for len in [bytes.len() / 2, bytes.len() - 1] {
        std::fs::write(&last, &bytes[..len]).unwrap();
        let cut = status();
        assert!(!cut.split, "{len}: {cut:?}");
        assert_eq!(cut.files.len(), 1, "{len}: {cut:?}");
    }
    split_recycling(&demo, &|_| Err("in use".to_string()));
    let beside = status();
    assert!(beside.split, "{beside:?}");
    assert!(beside.files[1].ends_with(" (2).dem"), "{beside:?}");
    // And the split takes that piece as it is, rather than writing a `(3)`.
    let again = split_recycling(&demo, &never);
    let already: Vec<usize> = again.already.iter().map(|w| w.index).collect();
    assert_eq!(already, [0, 1], "{again:?}");
    assert!(again.already[1].path.ends_with(" (2).dem"), "{again:?}");
    assert!(again.written.is_empty(), "{again:?}");
}

/// A piece's last bytes are its last directory entry's length, which reading
/// its map doesn't need: one cut there is cut short all the same (#2368).
#[test]
fn a_piece_cut_in_its_last_bytes_is_written_again() {
    let (_dir, demo) =
        demo_in_own_folder("split_two_maps_last_byte", &two_map_demo(f32::MAX, false));
    let (piece, bytes) = first_map_piece(&demo);
    std::fs::write(&piece, &bytes[..bytes.len() - 1]).unwrap();
    let done = split_recycling(&demo, &delete);
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0, 1], "{done:?}");
    assert_eq!(done.cut_short.len(), 1);
}

/// A whole demo of something else under a piece's name isn't Studio's to
/// throw away: it stays, and the map is written beside it (#2368).
#[test]
fn another_whole_demo_under_a_pieces_name_is_left_alone() {
    let (_dir, demo) = demo_in_own_folder("split_two_maps_other", &two_map_demo(f32::MAX, false));
    let (piece, _) = first_map_piece(&demo);
    let other = std::fs::read(&demo).unwrap();
    std::fs::write(&piece, &other).unwrap();
    let done = split_recycling(&demo, &never);
    assert!(done.cut_short.is_empty(), "{:?}", done.cut_short);
    assert!(done.written[0].path.ends_with(" (2).dem"), "{done:?}");
    assert_eq!(std::fs::read(&piece).unwrap(), other);
}

/// A piece another program holds can't be read, which doesn't make it cut
/// short: it stays, and the map is written beside it (#2368).
#[cfg(windows)]
#[test]
fn a_piece_that_cannot_be_read_now_is_left_alone() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_dir, demo) = demo_in_own_folder("split_two_maps_held", &two_map_demo(f32::MAX, false));
    let (piece, bytes) = first_map_piece(&demo);
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&piece)
        .unwrap();
    let done = split_recycling(&demo, &never);
    drop(held);
    assert!(done.cut_short.is_empty(), "{:?}", done.cut_short);
    assert!(done.written[0].path.ends_with(" (2).dem"), "{done:?}");
    assert_eq!(std::fs::read(&piece).unwrap(), bytes);
}

/// Splits once named a piece `<demo>_<map>.dem`, a name a player's own
/// recording can have. One that is damaged is theirs to repair, not a piece
/// an old split left: it stays, and the piece takes today's name (#2368).
#[test]
fn a_damaged_demo_with_the_name_splits_used_before_is_left_alone() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_own", &two_map_demo(f32::MAX, false));
    let maps: Vec<String> = demo_segments(&demo)
        .unwrap()
        .into_iter()
        .map(|s| s.map)
        .collect();
    let maps: Vec<&str> = maps.iter().map(String::as_str).collect();
    let own = dir
        .path()
        .join(format!("{}.dem", old_split_name_at("two", &maps, 0)));
    std::fs::write(&own, b"HLDEMO, then a crash").unwrap();
    let done = split_recycling(&demo, &never);
    assert!(done.cut_short.is_empty(), "{:?}", done.cut_short);
    assert_eq!(done.written.len(), 2);
    assert!(!done.written.iter().any(|w| w.path.contains(" (2)")));
    assert_eq!(std::fs::read(&own).unwrap(), b"HLDEMO, then a crash");
    let again = split_recycling(&demo, &never);
    assert_eq!(again.already.len(), 2, "{again:?}");
}

/// The cut-short file goes only once the new piece is on the disk: a write
/// that fails (a full disk) leaves it where it was (#2368).
#[test]
fn a_cut_short_piece_stays_when_the_new_one_cannot_be_written() {
    let (_dir, demo) = demo_in_own_folder("split_two_maps_full", &two_map_demo(f32::MAX, false));
    let (piece, bytes) = first_map_piece(&demo);
    std::fs::write(&piece, &bytes[..bytes.len() / 2]).unwrap();
    take_every_part_name(&piece);
    let done = split_recycling(&demo, &never);
    assert_eq!(done.failed.len(), 1, "{done:?}");
    assert_eq!(
        std::fs::metadata(&piece).unwrap().len(),
        bytes.len() as u64 / 2
    );
}

/// A piece whose write fails leaves nothing under the piece's name, so no
/// later split takes it as already there (#2368).
#[test]
fn a_piece_that_could_not_be_written_leaves_nothing_under_its_name() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_no_write", &two_map_demo(f32::MAX, false));
    let segs = demo_segments(&demo).unwrap();
    let first = dir
        .path()
        .join(format!("{}.dem", split_name("two", &segs, &segs[0])));
    take_every_part_name(&first);
    let err =
        split_file_cancellable(&demo, Keep::These(&[0]), &[], &mut |_| {}, &|| false).unwrap_err();
    assert!(err.contains(&first.display().to_string()), "{err}");
    assert!(!first.exists());
}

/// A split of both maps that could only write the first fails, naming the
/// file it wrote; splitting again writes the other map alone, so a retry never
/// leaves `name (2).dem` copies of the maps that went through (#876, #2368).
#[test]
fn a_retry_after_one_map_failed_writes_only_that_map() {
    let (dir, demo) = demo_in_own_folder("split_two_maps_retry", &two_map_demo(f32::MAX, false));
    let segs = demo_segments(&demo).unwrap();
    let piece_of = |map: usize| {
        dir.path()
            .join(format!("{}.dem", split_name("two", &segs, &segs[map])))
    };
    take_every_part_name(&piece_of(1));
    let failed = split_recycling(&demo, &never);
    assert_eq!(failed.written.len(), 1, "{failed:?}");
    assert_eq!(std::path::Path::new(&failed.written[0].path), piece_of(0));
    assert_eq!(failed.failed.len(), 1, "{failed:?}");
    assert_eq!(failed.failed[0].index, 1);
    let error = failed.unless_failed().unwrap_err();
    let first = piece_of(0)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    assert!(error.contains(&first), "{error}");

    for name in files_beside(&demo).iter().filter(|n| n.ends_with(".part")) {
        std::fs::remove_file(dir.path().join(name)).unwrap();
    }
    let retried = split_recycling(&demo, &never);
    let already: Vec<usize> = retried.already.iter().map(|w| w.index).collect();
    let written: Vec<usize> = retried.written.iter().map(|w| w.index).collect();
    assert_eq!((already, written), (vec![0], vec![1]), "{retried:?}");
    let files = files_beside(&demo);
    assert_eq!(files.len(), 3, "the demo and two pieces: {files:?}");
    assert!(!files.iter().any(|f| f.contains("(2)")), "{files:?}");
}

/// The Split Maps tab's ticked maps are written as asked, piece or not.
#[test]
fn ticked_maps_are_written_even_when_their_piece_is_there() {
    let (dir, demo) = demo_in_own_folder(
        "split_two_maps_ticked_there",
        &two_map_demo(f32::MAX, false),
    );
    let segs = demo_segments(&demo).unwrap();
    let first = dir
        .path()
        .join(format!("{}.dem", split_name("two", &segs, &segs[0])));
    std::fs::write(&first, b"an older split's piece").unwrap();
    let done =
        split_file_cancellable(&demo, Keep::These(&[0]), &[], &mut |_| {}, &|| false).unwrap();
    let written: Vec<usize> = done.written.iter().map(|w| w.index).collect();
    assert_eq!(written, [0], "{done:?}");
    assert!(done.already.is_empty(), "{:?}", done.already);
}

#[test]
fn a_saved_map_never_takes_a_name_already_there() {
    let dir = Scratch::new("split_save");
    std::fs::write(dir.join("m_split1_anzio.dem"), b"old").unwrap();
    let (p, _) = write_piece(&dir, "m_split1_anzio", b"new", None, &never).unwrap();
    assert_eq!(p, dir.join("m_split1_anzio (2).dem"));
    assert_eq!(
        std::fs::read(dir.join("m_split1_anzio.dem")).unwrap(),
        b"old"
    );
    assert_eq!(std::fs::read(&p).unwrap(), b"new");
    let files = std::fs::read_dir(dir.path()).unwrap().count();
    assert_eq!(files, 2, "the old one and the new one, no part file");
}

/// Studio closed while a map was being written: what is left is not a demo,
/// and the map does not count as already split.
#[test]
fn a_map_cut_off_midway_does_not_count_as_already_split() {
    let dir = Scratch::new("split_cut_off");
    let target = dir.join("m_split1_anzio.dem");
    let part = write_part(&target, b"half a map").unwrap();
    assert!(part.is_file() && !target.exists());
    assert_ne!(part.extension(), target.extension());
    let found = crate::demo_maps_scan::split_files(&dir.join("m.dem"), &["dod_anzio".into()]);
    assert_eq!(found, [None]);
}

/// Only a split's own part files go, and only once nothing can still be
/// writing them.
#[test]
fn a_split_clears_the_part_files_splits_cut_off_left() {
    use crate::patch::protocol47_files::recover::ORPHAN_PART_AGE;
    let dir = Scratch::new("split_sweep");
    // No process has this id.
    let left = |name: &str| dir.join(format!("{name}.999999999-0.part"));
    let own = dir.join(format!("m_split2_flash.dem.{}-0.part", std::process::id()));
    let gone = [left("m_split1_anzio.dem"), left("other_split12_flash.dem")];
    let stay = [
        // A convert's, one a convert record names, one being written.
        left("m.dem"),
        left("m_split3_named.dem"),
        own,
        dir.join("m_split1_anzio.dem.999999999-0.undo.part"),
        // Not Studio's part naming, and demos.
        dir.join("m_split1_anzio.part"),
        dir.join("m_split1_anzio.dem"),
        dir.join("m.dem"),
    ];
    for file in gone.iter().chain(&stay) {
        std::fs::write(file, b"x").unwrap();
    }
    let named = std::iter::once(hl_demo_auditor::comparable_path(&stay[1])).collect();
    let demo = dir.join("m.dem");
    let now = std::time::SystemTime::now();
    assert!(sweep_left_parts(&demo, &named, now).is_empty(), "too new");
    let mut removed = sweep_left_parts(&demo, &named, now + 2 * ORPHAN_PART_AGE);
    removed.sort();
    assert_eq!(removed, gone);
    assert!(stay.iter().all(|file| file.exists()));
}

#[test]
fn a_map_that_cannot_be_placed_leaves_no_part_file() {
    let dir = Scratch::new("split_not_placed");
    let part = write_part(&dir.join("m_split1_anzio.dem"), b"a map").unwrap();
    let err = place_part(&part, &dir.join("no such folder"), "m_split1_anzio").unwrap_err();
    assert!(err.contains("no such folder"), "{err}");
    assert!(!part.exists());
}

/// A virus scan opens the part file just written: the save waits for it.
#[cfg(windows)]
#[test]
fn a_part_file_held_for_a_moment_is_still_placed() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("split_part_held");
    let part = write_part(&dir.join("m_split1_anzio.dem"), b"a map").unwrap();
    // Shared for reading and writing, not for a rename.
    let held = std::fs::File::options()
        .read(true)
        .share_mode(3)
        .open(&part)
        .unwrap();
    assert!(move_no_replace(&part, &dir.join("refused.dem")).is_err());
    let scan = std::thread::spawn(move || {
        std::thread::sleep(crate::sys::file_in_use::IN_USE_PAUSE);
        drop(held);
    });
    let placed = place_part(&part, &dir, "m_split1_anzio").unwrap();
    scan.join().unwrap();
    assert_eq!(std::fs::read(placed).unwrap(), b"a map");
}
