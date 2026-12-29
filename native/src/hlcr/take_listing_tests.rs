use std::io::Error;

use super::*;
use crate::test_support::Scratch;

fn write(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"a file").unwrap();
}

fn listing(block: &Path) -> TakeListing {
    match look_at(block, &Disk::real()) {
        BlockFolder::HoldsFiles(listing) => listing,
        other => panic!("nothing listed: {other:?}"),
    }
}

/// The real disk, but with every drive there or none.
fn look(block: &Path, drives_answer: bool) -> BlockFolder {
    let disk = Disk {
        list: &list_folder,
        drive_answers: &|_| drives_answer,
    };
    look_at(block, &disk)
}

#[test]
fn a_folder_that_is_not_there_is_empty_only_when_its_drive_is() {
    let root = Scratch::new("listing_missing");
    let gone = root.join("gone");
    assert_eq!(look(&gone, true), BlockFolder::Empty);
    assert_eq!(look(&gone, false), BlockFolder::DriveGone);
    // A file where the folder should be can't be listed.
    write(&gone);
    assert!(matches!(look(&gone, true), BlockFolder::Unreadable(_)));
    assert_eq!(look(&gone, false), BlockFolder::DriveGone);
}

#[test]
fn studios_own_files_and_empty_folders_are_nothing() {
    let block = Scratch::new("listing_own");
    for own in [
        take_meta::TAKE_FILE,
        crate::obs::take_state::FILE,
        "take0000/dodstudio_preview/all/frame_0.jpg",
    ] {
        write(&block.join(own));
    }
    std::fs::create_dir_all(block.join("take0000/all")).unwrap();
    assert_eq!(look(block.path(), true), BlockFolder::Empty);
}

/// A stream folder nobody could open is not one that isn't there.
#[test]
fn one_folder_that_cannot_be_listed_leaves_the_whole_take_unread() {
    let block = Scratch::new("listing_denied");
    write(&block.join("take0000/all/video.avi"));
    write(&block.join("take0000/hudalpha/video.avi"));
    let denied = |folder: &Path| {
        if folder.ends_with("hudalpha") {
            Err(Error::from(ErrorKind::PermissionDenied))
        } else {
            list_folder(folder)
        }
    };
    let look = |drives_answer: bool| {
        let disk = Disk {
            list: &denied,
            drive_answers: &|_| drives_answer,
        };
        look_at(block.path(), &disk)
    };
    assert!(matches!(look(true), BlockFolder::Unreadable(_)));
    // The drive went away while it was read.
    assert_eq!(look(false), BlockFolder::DriveGone);
}

/// A folder inside the take can go between two reads: that is no empty take.
#[test]
fn a_folder_that_goes_while_it_is_read_is_not_an_empty_take() {
    let block = Scratch::new("listing_went");
    std::fs::create_dir_all(block.join("take0000")).unwrap();
    let went = |folder: &Path| {
        if folder.ends_with("take0000") {
            Err(Error::from(ErrorKind::NotFound))
        } else {
            list_folder(folder)
        }
    };
    let disk = Disk {
        list: &went,
        drive_answers: &|_| true,
    };
    assert!(matches!(
        look_at(block.path(), &disk),
        BlockFolder::Unreadable(_)
    ));
}

#[cfg(unix)]
#[test]
fn a_take_behind_a_link_that_leads_nowhere_is_unread() {
    let root = Scratch::new("listing_dead_link");
    std::os::unix::fs::symlink(root.join("unplugged"), root.join("captures")).unwrap();
    for block in ["captures/session/block", "captures"] {
        assert_eq!(
            look(&root.join(block), true),
            BlockFolder::Unreadable(crate::messages::take_verdict::DEAD_LINK.to_string())
        );
    }
}

#[cfg(windows)]
#[test]
fn a_take_behind_a_junction_that_leads_nowhere_is_unread() {
    let root = Scratch::new("listing_dead_junction");
    let target = root.join("unplugged");
    std::fs::create_dir_all(&target).unwrap();
    let link = root.join("captures");
    crate::sys::junction::create(&link, &target).unwrap();
    std::fs::remove_dir(&target).unwrap();
    let looked = [link.join("session").join("block"), link.clone()].map(|b| look(&b, true));
    crate::sys::junction::remove(&link).unwrap();
    let dead = BlockFolder::Unreadable(crate::messages::take_verdict::DEAD_LINK.to_string());
    assert_eq!(looked, [dead.clone(), dead]);
}

#[cfg(unix)]
#[test]
fn a_link_in_a_take_is_something_it_holds() {
    let block = Scratch::new("listing_link");
    std::os::unix::fs::symlink("elsewhere", block.join("all")).unwrap();
    assert!(matches!(
        look(block.path(), true),
        BlockFolder::HoldsFiles(_)
    ));
}

#[test]
fn the_newest_take_folder_that_holds_a_file_is_the_take() {
    let block = Scratch::new("listing_newest");
    write(&block.join("stray.txt"));
    assert_eq!(listing(block.path()).newest_take(), block.path());
    write(&block.join("take9999/sound.wav"));
    write(&block.join("Take10000/odd.bin"));
    std::fs::create_dir_all(block.join("take10001/all")).unwrap();
    assert_eq!(
        listing(block.path()).newest_take(),
        block.join("Take10000"),
        "take10001 holds nothing"
    );
}

#[test]
fn a_stream_folder_is_known_by_what_it_holds() {
    let take = Scratch::new("listing_streams");
    write(&take.join("a_video/video.mp4"));
    for frame in ["00000.BMP", "00001.bmp", "00002.bmp", "00001 copy.bmp"] {
        write(&take.join("b_frames").join(frame));
    }
    write(&take.join("c_no_first/00001.bmp"));
    write(&take.join("d_tga/00000.tga"));
    std::fs::create_dir_all(take.join("e_empty")).unwrap();
    write(&take.join("f_notes/notes.txt"));
    std::fs::create_dir_all(take.join("hudalpha")).unwrap();
    write(&take.join("HudColor/Thumbs.db"));
    let holds: Vec<StreamHolds> = listing(take.path())
        .streams(take.path())
        .into_iter()
        .map(|stream| stream.holds)
        .collect();
    assert_eq!(
        holds,
        [
            StreamHolds::Video(take.join("a_video").join("video.mp4")),
            StreamHolds::Frames(3),
            StreamHolds::NoVideo,
            StreamHolds::NoVideo,
            StreamHolds::NotAStream,
            StreamHolds::NotAStream,
            StreamHolds::NoVideo,
            StreamHolds::NoVideo,
        ]
    );
}

/// `video.avi` first, then the rest in the scan's order, in any case.
#[test]
fn a_streams_video_is_the_one_the_scan_picks() {
    let names = |files: &[&str]| {
        let files: Vec<&Path> = files.iter().map(Path::new).collect();
        stream_video(&files).map(name_of)
    };
    assert_eq!(names(&["video.mkv", "Video.AVI"]).unwrap(), "Video.AVI");
    assert_eq!(names(&["video.mov", "video.mp4"]).unwrap(), "video.mp4");
    assert_eq!(names(&["other.avi", "video.flv"]), None);
}

#[cfg(unix)]
#[test]
fn a_link_in_place_of_a_stream_is_one_without_a_video() {
    let take = Scratch::new("listing_stream_link");
    write(&take.join("all/video.avi"));
    std::os::unix::fs::symlink("elsewhere", take.join("hudcolor")).unwrap();
    std::os::unix::fs::symlink("elsewhere", take.join("other")).unwrap();
    let streams = listing(take.path()).streams(take.path());
    assert_eq!(streams.len(), 2);
    assert_eq!(streams[1].name, "hudcolor");
    assert_eq!(streams[1].holds, StreamHolds::NoVideo);
}

/// Streams right in the block folder, beside a `take*` folder with nothing in
/// it, which is no stream.
#[test]
fn an_empty_take_folder_is_not_a_stream_of_the_block() {
    let block = Scratch::new("listing_block_streams");
    write(&block.join("all/video.avi"));
    std::fs::create_dir_all(block.join("take0000")).unwrap();
    let listing = listing(block.path());
    assert_eq!(listing.newest_take(), block.path());
    assert_eq!(listing.streams(block.path()).len(), 1);
}

#[test]
fn a_take_holds_only_sound_when_no_other_file_is_in_it() {
    let block = Scratch::new("listing_only_sound");
    let take = block.join("take0000");
    write(&take.join("sound.WAV"));
    std::fs::create_dir_all(take.join("all")).unwrap();
    assert!(listing(block.path()).holds_only_sound(&take));
    for other in ["all/00000.tga", "all/sound.wav"] {
        write(&take.join(other));
        assert!(!listing(block.path()).holds_only_sound(&take), "{other}");
        std::fs::remove_file(take.join(other)).unwrap();
    }
}
