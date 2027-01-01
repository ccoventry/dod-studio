//! A permanent delete another program's open file stops: it removes nothing
//! when the look finds the file, and leaves a take when it is opened later.

use super::*;
use crate::hlcr::take_cleanup::streams_on_disk;
use crate::test_support::Scratch;

const STREAMS: [&str; 3] = ["all", "hudalpha", "hudcolor"];
const FRAMES: usize = 20;

struct Setup {
    capture: Scratch,
    _records: Scratch,
    block: PathBuf,
    take: PathBuf,
}

impl Setup {
    /// A block with its take file and a take holding a wav and the stream
    /// folders of a separate HUD, each with `files`.
    fn new(tag: &str, files: &[String]) -> Self {
        let records = Scratch::new(format_args!("take_delete_stopped_records_{tag}"));
        take_record::use_store_for_test(records.path());
        let capture = Scratch::new(format_args!("take_delete_stopped_{tag}"));
        let block = capture.join("session_1").join("dodstudio_chain_01_b0");
        let take = block.join("take0000");
        for stream in STREAMS {
            std::fs::create_dir_all(take.join(stream)).unwrap();
            for file in files {
                std::fs::write(take.join(stream).join(file), b"b").unwrap();
            }
        }
        std::fs::write(take.join("sound.wav"), b"wavdata").unwrap();
        take_meta::write(&block, &SessionMeta::new("s", 120)).unwrap();
        Self {
            capture,
            _records: records,
            block,
            take,
        }
    }

    fn frames(tag: &str) -> Self {
        let names: Vec<String> = (0..FRAMES).map(|i| format!("{i:05}.bmp")).collect();
        Self::new(tag, &names)
    }

    fn videos(tag: &str) -> Self {
        Self::new(tag, &[scanner::VIDEO_FILE.to_string()])
    }

    fn delete(&self) -> Result<TakeDeletion, String> {
        delete_take_permanently(&self.take, &[self.capture.path().to_path_buf()])
    }

    /// A delete that stops at `held`, opened once the look was over.
    fn stop_at(&self, held: &str) {
        let plan =
            plan_take_deletion(&self.take, &[self.capture.path().to_path_buf()]).expect("a take");
        let contents = contents_in_delete_order(&plan.recycle).unwrap();
        check_none_held(&contents).expect("nothing is held yet");
        let held = self.take.join(held);
        let stopped = holding(&held, || remove_contents(&contents));
        assert_eq!(stopped.map_err(|(path, _)| path), Err(held));
    }

    /// Everything in the block folder.
    fn files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = walkdir::WalkDir::new(&self.block)
            .into_iter()
            .map(|e| e.unwrap().into_path())
            .collect();
        files.sort();
        files
    }

    fn frames_left(&self, stream: &str) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.take.join(stream))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

/// Runs `delete` while this test thread can't delete `held`.
fn holding<T>(held: &Path, delete: impl FnOnce() -> T) -> T {
    HELD.with(|h| *h.borrow_mut() = Some(held.to_path_buf()));
    let result = delete();
    HELD.with(|h| *h.borrow_mut() = None);
    result
}

#[test]
fn a_delete_that_finds_a_held_file_removes_nothing() {
    let frames: fn(&str) -> Setup = Setup::frames;
    let videos: fn(&str) -> Setup = Setup::videos;
    for (take, held) in [
        (frames, "all/00010.bmp"),
        (frames, "hudalpha/00000.bmp"),
        (frames, "sound.wav"),
        (videos, "all/video.avi"),
        (videos, "hudalpha/video.avi"),
        (videos, "sound.wav"),
    ] {
        let setup = take("look");
        let before = setup.files();
        // Through its components, so its slashes are the system's, as in the
        // error.
        let held: PathBuf = setup.take.join(held).components().collect();
        let error = holding(&held, || setup.delete()).unwrap_err();
        assert!(error.contains(&held.display().to_string()), "{error}");
        assert_eq!(setup.files(), before, "held {}", held.display());
        setup.delete().expect("let go, it can be deleted");
        assert!(!setup.block.exists());
    }
}

/// The same with a real open file, which only Windows refuses to delete.
#[cfg(windows)]
#[test]
fn a_delete_that_finds_an_open_file_removes_nothing() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x1;
    let setup = Setup::frames("open");
    let before = setup.files();
    let open = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(setup.take.join("all").join("00010.bmp"))
        .unwrap();
    assert!(setup.delete().is_err());
    assert_eq!(setup.files(), before);
    drop(open);
    setup.delete().expect("let go, it can be deleted");
    assert!(!setup.block.exists());
}

/// Whichever file stops it, what is left is a take with every stream it
/// had, so its rows still match its history and it can be deleted again.
#[test]
fn a_delete_stopped_by_any_file_leaves_a_take_that_can_be_deleted_again() {
    for held in [
        "all/00010.bmp",
        "all/00019.bmp",
        "hudalpha/00010.bmp",
        "hudcolor/00001.bmp",
        "sound.wav",
    ] {
        let setup = Setup::frames("any_file");
        setup.stop_at(held);
        let mut streams = streams_on_disk(&setup.take);
        streams.sort();
        assert_eq!(streams, ["all", "hud:hudcolor"], "stopped at {held}");
        assert_eq!(take_meta::recorded_fps(&setup.take), Some(120));
        setup.delete().expect("a take still");
        assert!(!setup.block.exists(), "stopped at {held}");
    }
}

/// A stream's first frame goes with the last few files. Held, it leaves a
/// take too, if not every stream of it.
#[test]
fn a_delete_stopped_by_a_first_frame_can_be_done_again() {
    for stream in STREAMS {
        let setup = Setup::frames("first_frame");
        setup.stop_at(&format!("{stream}/00000.bmp"));
        assert_eq!(setup.frames_left(stream), ["00000.bmp"]);
        setup.delete().expect("a take still");
        assert!(!setup.block.exists());
    }
}

/// The same for a take whose block folder stays (a file of the user's is in
/// it).
#[test]
fn a_stopped_delete_in_a_block_that_stays_leaves_a_take_too() {
    let setup = Setup::frames("stays");
    let notes = setup.block.join("notes.txt");
    std::fs::write(&notes, b"mine").unwrap();
    setup.stop_at("all/00010.bmp");
    setup.delete().expect("a take still");
    assert!(!setup.take.exists());
    assert!(notes.is_file());
}

/// Frames go from the last one back in every stream at once: the ones left
/// are the clip's start with no gap, and the HUD still runs as long as the
/// picture, give or take the frame it stopped at.
#[test]
fn the_frames_a_stopped_delete_leaves_have_no_gap_and_end_together() {
    for stream in STREAMS {
        let setup = Setup::frames("no_gap");
        setup.stop_at(&format!("{stream}/00007.bmp"));
        for other in STREAMS {
            let left = setup.frames_left(other);
            assert!((7..=8).contains(&left.len()), "{stream}, {other}: {left:?}");
            let from_the_start: Vec<String> =
                (0..left.len()).map(|i| format!("{i:05}.bmp")).collect();
            assert_eq!(left, from_the_start, "{stream}, {other}");
        }
    }
}

/// A direct-to-video take: a held picture leaves it with its sound.
#[test]
fn a_delete_stopped_by_the_video_keeps_the_sound() {
    let setup = Setup::videos("video");
    setup.stop_at("all/video.avi");
    assert!(setup.take.join("sound.wav").is_file());
    assert_eq!(streams_on_disk(&setup.take), ["all"]);
    setup.delete().expect("a take still");
    assert!(!setup.block.exists());
}

/// A drive pulled out partway leaves nothing to find at any of its paths, and
/// what was still to go is on it.
#[test]
fn a_take_on_a_drive_that_went_is_not_deleted() {
    let take = Setup::frames("drive_went");
    let (session, linked) = (take.block.parent().unwrap(), take.capture.join("linked"));
    crate::sys::file_presence::link_folder(&linked, session);
    let block = linked.join(take.block.file_name().unwrap());
    let contents = contents_in_delete_order(std::slice::from_ref(&block)).unwrap();
    std::fs::rename(session, take.capture.join("unplugged")).unwrap();
    let removed = remove_all(std::slice::from_ref(&block), &contents);
    assert_eq!(removed.map_err(|(path, _)| path), Err(block));
}

/// One deleted elsewhere meanwhile, on a drive that is there, is gone.
#[test]
fn a_take_already_deleted_is_done() {
    let take = Setup::frames("already_deleted");
    let paths = [take.block.clone()];
    let contents = contents_in_delete_order(&paths).unwrap();
    std::fs::remove_dir_all(take.block.parent().unwrap()).unwrap();
    assert!(remove_all(&paths, &contents).is_ok());
}
