//! Combines whose FFmpeg stands still, with a script in its place
//! (`ffmpeg_stand_in`): in the join, and as it reads a clip before the join
//! and the video after it.

use super::*;
use crate::hlcr::ffmpeg_stand_in::{Does, Runs, StandIn};
use crate::test_support::{Scratch, ends_in_time};
use std::time::Duration;

const LIMIT: StallLimit = StallLimit(Duration::from_secs(3));

/// Two clips of 2 s, with an older `joined.mp4` beside them.
fn clips(dir: &Scratch) -> Vec<PathBuf> {
    std::fs::write(dir.join("joined.mp4"), "older").unwrap();
    ["a.mp4", "b.mp4"]
        .map(|name| {
            std::fs::write(dir.join(name), "a clip").unwrap();
            dir.join(name)
        })
        .to_vec()
}

fn video(dir: &Scratch) -> String {
    let text = std::fs::read_to_string(dir.join("joined.mp4")).unwrap();
    text.trim().to_string()
}

fn ffmpeg<'a>(stand_in: &'a StandIn, cancel: &'a AtomicBool, limit: StallLimit) -> Ffmpeg<'a> {
    Ffmpeg {
        path: &stand_in.path,
        cancel,
        limit,
    }
}

/// Ended and run once more, which gives a whole video, or an error with the
/// older video as it was.
#[tokio::test]
async fn a_join_that_stands_still_is_run_once_more() {
    let never = AtomicBool::new(false);
    for (name, does, whole) in [
        ("once", &[Does::StopsUnfinished, Does::Works][..], true),
        ("twice", &[Does::StopsUnfinished][..], false),
    ] {
        let dir = Scratch::new(format_args!("combine_stall_{name}"));
        let runs = Runs {
            writes: does,
            ..Runs::default()
        };
        let stand_in = StandIn::new(dir.path(), runs);
        let plan = ends_in_time(plan(&stand_in.path, &clips(&dir))).await;
        let (plan, output) = (plan.unwrap(), dir.join("joined.mp4"));
        let joining = combine_with(ffmpeg(&stand_in, &never, LIMIT), &plan, &output, |_| {});
        let joined = ends_in_time(joining).await;
        assert_eq!(stand_in.writes(), 2, "{name}");
        assert!(!dir.join("joined.partial.mp4").exists(), "{name}");
        if whole {
            assert_eq!(joined, Ok(()));
            assert_eq!(video(&dir), "whole");
        } else {
            let why = joined.unwrap_err();
            assert!(
                why.contains("No video was saved, and the clips are as they were"),
                "{why}"
            );
            assert_eq!(video(&dir), "older");
        }
    }
}

/// Sets `cancel` once `when` holds.
async fn cancel_once(cancel: &AtomicBool, when: impl Fn() -> bool) {
    while !when() {
        tokio::time::sleep(Duration::from_millis(16)).await;
    }
    cancel.store(true, Ordering::Relaxed);
}

#[tokio::test]
async fn cancel_works_while_a_clip_is_checked() {
    let dir = Scratch::new("combine_stall_check");
    let runs = Runs {
        probes: &[Does::PrintsNothing],
        ..Runs::default()
    };
    let stand_in = StandIn::new(dir.path(), runs);
    let clips = clips(&dir);
    let cancel = AtomicBool::new(false);
    let (planned, ()) = tokio::join!(
        ends_in_time(plan_with_progress(
            &stand_in.path,
            &clips,
            &cancel,
            |_, _| {}
        )),
        cancel_once(&cancel, || stand_in.probes() == 1)
    );
    assert!(is_cancelled(&planned.unwrap_err()));
}

#[tokio::test]
async fn cancel_works_while_the_length_is_read() {
    let dir = Scratch::new("combine_stall_length");
    let runs = Runs {
        probes: &[Does::Works, Does::Works, Does::PrintsNothing],
        ..Runs::default()
    };
    let stand_in = StandIn::new(dir.path(), runs);
    let plan = ends_in_time(plan(&stand_in.path, &clips(&dir)))
        .await
        .unwrap();
    let cancel = AtomicBool::new(false);
    let output = dir.join("joined.mp4");
    let joining = combine_with(
        ffmpeg(&stand_in, &cancel, StallLimit::default()),
        &plan,
        &output,
        |_| {},
    );
    let (joined, ()) = tokio::join!(
        ends_in_time(joining),
        cancel_once(&cancel, || stand_in.probes() == 3)
    );
    assert!(is_cancelled(&joined.unwrap_err()));
    assert!(!dir.join("joined.partial.mp4").exists());
    assert_eq!(video(&dir), "older");
}

/// Without Cancel too: the clip is named, and nothing waits for ever.
#[tokio::test]
async fn a_clip_ffmpeg_says_nothing_about_is_named() {
    let dir = Scratch::new("combine_stall_probe");
    let runs = Runs {
        probes: &[Does::PrintsNothing],
        ..Runs::default()
    };
    let stand_in = StandIn::new(dir.path(), runs);
    let clip = dir.join("a.mp4");
    let asked = probe_within(&stand_in.path, &clip, LIMIT.0);
    let why = ends_in_time(asked).await.unwrap_err();
    assert!(why.contains("a.mp4") && why.contains("in 3 s"), "{why}");
}

/// Nothing is known of the clip then, so it isn't called cut short.
#[tokio::test]
async fn a_clip_that_cannot_be_read_in_time_is_not_called_damaged() {
    let dir = Scratch::new("combine_stall_reread");
    let runs = Runs {
        // Both clips, the joined video, then the first clip again.
        probes: &[Does::Works, Does::Works, Does::Works, Does::PrintsNothing],
        ..Runs::default()
    };
    let stand_in = StandIn::new(dir.path(), runs);
    let plan = ends_in_time(plan(&stand_in.path, &clips(&dir))).await;
    let (mut plan, output) = (plan.unwrap(), dir.join("joined.mp4"));
    // Longer than the video comes out, so the clips are read again.
    plan.clips[0].duration_secs = 60.0;
    let never = AtomicBool::new(false);
    let joining = combine_with(ffmpeg(&stand_in, &never, LIMIT), &plan, &output, |_| {});
    let why = ends_in_time(joining).await.unwrap_err();
    assert!(
        why.contains("gave no answer about") && why.contains("a.mp4"),
        "{why}"
    );
    assert_eq!(stand_in.probes(), 4);
    assert_eq!(video(&dir), "older");
}
