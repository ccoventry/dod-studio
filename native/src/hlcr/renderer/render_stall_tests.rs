//! Renders whose FFmpeg stands still, or only looks as if it did, with a
//! script in its place (`ffmpeg_stand_in`): in one piece, in a segment and in
//! the join of the segments.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use super::SEGMENTS_DIR;
use super::tests::{bare_take, clip_for, config_for, render};
use crate::hlcr::config::{RenderCodec, RenderConfig};
use crate::hlcr::ffmpeg_stall::{StallLimit, for_tests::CANNOT_BE_ENDED};
use crate::hlcr::ffmpeg_stand_in::{Does, Runs, SHIM_WAIT_SECS, StandIn};
use crate::hlcr::renderer::segment_runners::SegmentRunners;
use crate::hlcr::renderer::{RenderUpdate, run_render_job};
use crate::hlcr::scanner::ClipData;
use crate::messages::ffmpeg_stall::TRYING_AGAIN;
use crate::test_support::{Scratch, ends_in_time, ends_within};

/// How long the stand-ins may stand still. Each does its one thing at least
/// twice as often.
const LIMIT: Duration = Duration::from_secs(3);

/// A take of three segments, its export folder, and a stand-in to render it.
struct Bench {
    root: Scratch,
    ffmpeg: StandIn,
    clip: ClipData,
    config: RenderConfig,
}

impl Bench {
    fn new(name: &str, segments: bool, runs: Runs<'_>) -> Self {
        let root = Scratch::new(format_args!("render_stall_{name}"));
        let take = bare_take(&root);
        let export = root.join("export");
        std::fs::create_dir_all(&export).unwrap();
        let ffmpeg = StandIn::new(root.path(), runs);
        let path = ffmpeg.path.to_string_lossy();
        let config = RenderConfig {
            resumable_renders: segments,
            stall_limit: StallLimit(LIMIT),
            ..config_for(&[&export], RenderCodec::ProRes422, &path)
        };
        Self {
            clip: clip_for(&take, None, false),
            config,
            ffmpeg,
            root,
        }
    }

    async fn render(&self) -> Vec<RenderUpdate> {
        render(self.clip.clone(), self.config.clone()).await
    }

    fn export(&self) -> PathBuf {
        self.root.join("export")
    }

    /// The videos in the export folder, unfinished ones too, with what is in
    /// them.
    fn videos(&self) -> Vec<(String, String)> {
        files_in(&self.export())
    }

    /// The segments left, unfinished ones too, without the folder's own files.
    fn segments(&self) -> Vec<(String, String)> {
        let Ok(folders) = std::fs::read_dir(self.export().join(SEGMENTS_DIR)) else {
            return Vec::new();
        };
        let mut left: Vec<_> = folders
            .flat_map(|folder| files_in(&folder.unwrap().path()))
            .collect();
        left.retain(|(name, _)| name.ends_with(".seg"));
        left
    }
}

fn files_in(folder: &Path) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (
                name,
                std::fs::read_to_string(&path).unwrap().trim().to_string(),
            )
        })
        .collect();
    files.sort();
    files
}

/// How the render ended: exactly one `Finished`, the last update.
fn ended(updates: &[RenderUpdate]) -> Result<(), String> {
    let ends = updates
        .iter()
        .filter(|u| matches!(u, RenderUpdate::Finished(..)));
    assert_eq!(ends.count(), 1, "{updates:?}");
    match updates.last() {
        Some(RenderUpdate::Finished(_, true, None)) => Ok(()),
        Some(RenderUpdate::Finished(_, false, Some(why))) => Err(why.clone()),
        other => panic!("{other:?}"),
    }
}

/// How often the row said that a run is tried again.
fn tries_again(updates: &[RenderUpdate]) -> usize {
    let again = |u: &&RenderUpdate| matches!(u, RenderUpdate::Speed(_, s) if s == TRYING_AGAIN);
    updates.iter().filter(again).count()
}

const WHOLE: &str = "whole";

/// Nothing printed, one frame repeated, or a stop after the last frame with
/// the file cut off: ended and run once more, then the row says what happened
/// and what to do, no video is left, and an older one of that name stays.
#[tokio::test]
async fn an_ffmpeg_that_stands_still_twice_fails_its_render() {
    for (name, does) in [
        ("silent", Does::PrintsNothing),
        ("one_frame", Does::RepeatsAFrame),
        ("unfinished", Does::StopsUnfinished),
    ] {
        let runs = Runs {
            writes: &[does],
            ..Runs::default()
        };
        let bench = Bench::new(name, false, runs);
        std::fs::write(bench.export().join("long take.mov"), "older").unwrap();
        let updates = bench.render().await;
        let why = ended(&updates).unwrap_err();
        assert!(
            why.starts_with("FFmpeg stopped responding twice and was ended. The take is still"),
            "{name}: {why}"
        );
        assert_eq!(tries_again(&updates), 1, "{name}");
        assert_eq!(bench.ffmpeg.writes(), 2, "{name}");
        let older = ("long take.mov".to_string(), "older".to_string());
        assert_eq!(bench.videos(), [older], "{name}");
        assert!(
            Path::new(&bench.clip.take_folder)
                .join("sound.wav")
                .exists()
        );
    }
}

/// The file the first run left half written is not what the second one
/// finishes.
#[tokio::test]
async fn an_ffmpeg_that_stands_still_once_gives_a_whole_video() {
    for (name, first) in [
        ("silent_once", Does::PrintsNothing),
        ("unfinished_once", Does::StopsUnfinished),
    ] {
        let runs = Runs {
            writes: &[first, Does::Works],
            ..Runs::default()
        };
        let bench = Bench::new(name, false, runs);
        let updates = bench.render().await;
        assert_eq!(ended(&updates), Ok(()), "{name}");
        assert_eq!(tries_again(&updates), 1, "{name}");
        assert_eq!(bench.ffmpeg.writes(), 2, "{name}");
        let whole = ("long take.mov".to_string(), WHOLE.to_string());
        assert_eq!(bench.videos(), [whole], "{name}");
    }
}

/// A silent FFmpeg that works, for three limits: one run, its own video.
#[tokio::test]
async fn a_silent_ffmpeg_that_works_is_left_alone() {
    for (name, does) in [("busy", Does::IsBusy), ("grows", Does::Grows)] {
        let runs = Runs {
            writes: &[does],
            ..Runs::default()
        };
        let bench = Bench::new(name, false, runs);
        let (updates, ()) = tokio::join!(bench.render(), async {
            tokio::time::sleep(LIMIT * 3).await;
            bench.ffmpeg.go();
        });
        assert_eq!(ended(&updates), Ok(()), "{name}");
        assert_eq!(tries_again(&updates), 0, "{name}");
        assert_eq!(bench.ffmpeg.writes(), 1, "{name}");
        assert_eq!(bench.videos().len(), 1, "{name}");
    }
}

/// The program on PATH may only start the real FFmpeg. What that one does
/// isn't seen, so it is never ended.
#[tokio::test]
async fn an_ffmpeg_behind_a_shim_is_left_alone() {
    assert!(Duration::from_secs(SHIM_WAIT_SECS) > LIMIT * 3);
    let runs = Runs {
        writes: &[Does::IsAShim],
        ..Runs::default()
    };
    let bench = Bench::new("shim", false, runs);
    let updates = bench.render().await;
    assert_eq!(ended(&updates), Ok(()));
    assert_eq!(tries_again(&updates), 0);
    assert_eq!(bench.ffmpeg.writes(), 1);
    assert_eq!(bench.videos().len(), 1);
}

/// Two FFmpegs must not write one file: with the first still there, no second
/// one is started.
#[tokio::test]
async fn an_ffmpeg_that_cannot_be_ended_is_not_tried_again() {
    let runs = Runs {
        writes: &[Does::PrintsNothing],
        ..Runs::default()
    };
    let bench = Bench::new("cannot_end", false, runs);
    CANNOT_BE_ENDED.set(true);
    let updates = bench.render().await;
    CANNOT_BE_ENDED.set(false);
    let why = ended(&updates).unwrap_err();
    assert!(why.contains("could not be ended"), "{why}");
    assert!(why.contains("restart the PC"), "{why}");
    assert_eq!(tries_again(&updates), 0);
    assert_eq!(bench.ffmpeg.writes(), 1);
    assert_eq!(bench.videos(), []);
}

/// The first segment stays for a Retry, which renders only the others. The
/// render gives its runner back, so the renders queued after it go on.
#[tokio::test]
async fn a_segment_that_stands_still_twice_keeps_the_finished_ones() {
    let runs = Runs {
        writes: &[Does::Works, Does::StopsUnfinished],
        ..Runs::default()
    };
    let mut bench = Bench::new("segment", true, runs);
    let runners = SegmentRunners::linked();
    bench.config.segment_runners = runners.clone();
    let updates = bench.render().await;
    let why = ended(&updates).unwrap_err();
    assert!(
        why.contains("any finished segments are still on the disk"),
        "{why}"
    );
    assert_eq!(bench.ffmpeg.writes(), 3);
    assert_eq!(bench.ffmpeg.segment_joins(), 0);
    let first = ("0000.seg".to_string(), WHOLE.to_string());
    assert_eq!(bench.segments(), [first]);
    assert_eq!(bench.videos(), []);
    assert_eq!(runners.snapshot().unwrap().running, 0);

    bench.ffmpeg.now_does(Runs::default());
    assert_eq!(ended(&bench.render().await), Ok(()));
    assert_eq!(bench.ffmpeg.writes(), 2, "segments 2 and 3");
    assert_eq!(bench.videos().len(), 1);
}

#[tokio::test]
async fn a_segment_that_stands_still_once_is_rendered_again() {
    let runs = Runs {
        writes: &[Does::Works, Does::StopsUnfinished, Does::Works],
        ..Runs::default()
    };
    let bench = Bench::new("segment_once", true, runs);
    let updates = bench.render().await;
    assert_eq!(ended(&updates), Ok(()));
    assert_eq!(tries_again(&updates), 1);
    assert_eq!(bench.ffmpeg.writes(), 4);
    assert_eq!(bench.videos().len(), 1);
    assert_eq!(bench.segments(), []);
}

/// Every segment stays, and a Retry only joins them.
#[tokio::test]
async fn a_join_that_stands_still_twice_keeps_every_segment() {
    let runs = Runs {
        segment_joins: &[Does::StopsUnfinished],
        ..Runs::default()
    };
    let bench = Bench::new("join", true, runs);
    let why = ended(&bench.render().await).unwrap_err();
    assert!(
        why.contains("any finished segments are still on the disk"),
        "{why}"
    );
    assert_eq!(
        (bench.ffmpeg.writes(), bench.ffmpeg.segment_joins()),
        (3, 2)
    );
    assert_eq!(bench.segments().len(), 3);
    assert_eq!(bench.videos(), []);

    bench.ffmpeg.now_does(Runs::default());
    assert_eq!(ended(&bench.render().await), Ok(()));
    assert_eq!(
        (bench.ffmpeg.writes(), bench.ffmpeg.segment_joins()),
        (0, 1)
    );
    let whole = ("long take.mov".to_string(), WHOLE.to_string());
    assert_eq!(bench.videos(), [whole]);
    assert_eq!(bench.segments(), []);
}

/// The segments are kept for the FFmpeg that made them, as the row says.
#[tokio::test]
async fn another_ffmpeg_starts_the_render_from_the_beginning() {
    let runs = Runs {
        writes: &[Does::Works, Does::StopsUnfinished],
        ..Runs::default()
    };
    let mut bench = Bench::new("other_ffmpeg", true, runs);
    let why = ended(&bench.render().await).unwrap_err();
    assert!(
        why.contains("starts this render from the beginning"),
        "{why}"
    );
    let other = StandIn::new(&bench.root.join("other"), Runs::default());
    bench.config.ffmpeg_path = other.path.to_string_lossy().into_owned();
    assert_eq!(ended(&bench.render().await), Ok(()));
    assert_eq!(other.writes(), 3);
    assert_eq!(bench.videos().len(), 1);
}

/// A render with the usual limit, cancelled as soon as `ready` says so: its
/// updates.
async fn cancelled_when(bench: &Bench, ready: impl Fn() -> bool) -> Vec<RenderUpdate> {
    let config = RenderConfig {
        stall_limit: StallLimit::default(),
        ..bench.config.clone()
    };
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let job = run_render_job(
        "9".to_string(),
        bench.clip.clone(),
        config,
        tx,
        cancel.clone(),
        Arc::new(Mutex::new(HashMap::new())),
    );
    let began = Instant::now();
    tokio::join!(ends_in_time(job), async {
        while !ready() && began.elapsed().as_secs() < SHIM_WAIT_SECS {
            tokio::time::sleep(Duration::from_millis(16)).await;
        }
        cancel.store(true, Ordering::Relaxed);
    });
    rx.try_iter().collect()
}

/// Cancel needs no limit to run out, and is no second try.
#[tokio::test]
async fn cancel_ends_an_ffmpeg_that_stands_still() {
    let runs = Runs {
        writes: &[Does::StopsUnfinished],
        ..Runs::default()
    };
    let bench = Bench::new("cancel", false, runs);
    let began = Instant::now();
    let updates = cancelled_when(&bench, || !bench.videos().is_empty()).await;
    assert!(began.elapsed() < Duration::from_secs(60));
    assert_eq!(ended(&updates), Err("Cancelled by user".to_string()));
    assert_eq!(bench.ffmpeg.writes(), 1);
    assert_eq!(bench.videos(), []);
}

/// The FFmpeg on PATH may only start the real one (Chocolatey, Scoop): Cancel
/// ends both, or the real one goes on writing its video (#2273).
#[cfg(windows)]
#[tokio::test]
async fn cancel_ends_the_ffmpeg_behind_a_shim_too() {
    let runs = Runs {
        writes: &[Does::IsAShim],
        ..Runs::default()
    };
    let bench = Bench::new("cancel_shim", false, runs);
    let began = Instant::now();
    let updates = cancelled_when(&bench, || bench.ffmpeg.real_one_runs()).await;
    assert_eq!(ended(&updates), Err("Cancelled by user".to_string()));
    assert!(!bench.ffmpeg.real_one_runs());
    assert_eq!(bench.videos(), [], "what the real one had open");
    assert!(
        began.elapsed() < Duration::from_secs(SHIM_WAIT_SECS),
        "it may have ended by itself"
    );
}

/// One line for each run that was ended, with what it was and what it did.
#[tokio::test]
async fn each_run_that_is_ended_is_logged_once() {
    let runs = Runs {
        writes: &[Does::StopsUnfinished],
        ..Runs::default()
    };
    let bench = Bench::new("logged", false, runs);
    let (tx, _rx) = mpsc::channel();
    let id = format!("stall-{}", std::process::id());
    let job = run_render_job(
        id.clone(),
        bench.clip.clone(),
        bench.config.clone(),
        tx,
        Arc::new(AtomicBool::new(false)),
        Arc::new(Mutex::new(HashMap::new())),
    );
    ends_in_time(job).await;
    let log = std::fs::read_to_string(crate::activity_log_path()).unwrap();
    let ours = format!("[render] job {id}: FFmpeg stood still for ");
    let lines: Vec<&str> = log.lines().filter(|l| l.contains(&ours)).collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    for (line, outcome) in lines.iter().zip(["trying it once more", "given up"]) {
        for part in [outcome, "Last frame: 100.", " s of CPU", " bytes"] {
            assert!(line.contains(part), "no {part}: {line}");
        }
    }
}

/// How a hang shows on CI: which segment, its last report and how long.
#[tokio::test]
#[should_panic(expected = "still going: [render] job 9, segment 2: running for ")]
async fn a_test_that_waits_too_long_names_the_segment() {
    let runs = Runs {
        writes: &[Does::Works, Does::PrintsNothing],
        ..Runs::default()
    };
    let mut bench = Bench::new("named", true, runs);
    bench.config.stall_limit = StallLimit::default();
    ends_within(Duration::from_secs(8), bench.render()).await;
}
