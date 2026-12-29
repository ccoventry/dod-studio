//! The watch on a real FFmpeg, which has some 20 threads and waits in ways no
//! stand-in does: one whose threads all wait for each other stands still, and
//! one at work never does. CI runs these on each FFmpeg version it has.

use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use super::{Run, StallLimit, end, for_tests};
use crate::messages::ffmpeg_stall::Work;
use crate::test_support::required_test_ffmpeg;

const LIMIT: Duration = Duration::from_secs(3);

/// Whether an FFmpeg run with `args` stands still within `long`, and what the
/// last look at it found, for a test that fails. Its stdout is read as a
/// render's is, or not at all.
async fn stands_still(args: &str, read: bool, long: Duration) -> (bool, String) {
    let mut cmd = Command::new(required_test_ffmpeg());
    #[cfg(windows)]
    cmd.creation_flags(crate::sys::CREATE_NO_WINDOW);
    cmd.args(["-loglevel", "error"])
        .args(args.split(' '))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true);
    let mut child = cmd.spawn().expect("FFmpeg starts");
    let mut lines = BufReader::new(child.stdout.take().expect("stdout is piped")).lines();
    let run = Run {
        who: "a real FFmpeg".to_string(),
        work: Work::Render,
        output: None,
        limit: StallLimit(LIMIT),
    };
    let mut watch = run.watch(&child);
    let watching = tokio::time::timeout(long, async {
        let mut turn = tokio::time::interval(Duration::from_millis(100));
        loop {
            tokio::select! {
                Ok(Some(line)) = lines.next_line(), if read => watch.line(&line),
                _ = turn.tick() => {
                    if watch.turn().await.is_some() {
                        return;
                    }
                }
            }
        }
    });
    let still = watching.await.is_ok();
    let look = for_tests::still_going();
    let exited = child.try_wait().expect("the child's state can be read");
    assert_eq!(exited, None, "FFmpeg ended by itself");
    assert!(end(&mut child).await);
    (still, look)
}

/// One picture every 10 s, by the clock: between two, the threads that read,
/// filter, encode and write wait for each other, as in a hang. If one of them
/// has a wait that isn't on the list (`sys::process_activity`), the message
/// has its number.
#[tokio::test]
#[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn a_real_ffmpeg_whose_threads_wait_for_each_other_stands_still() {
    let args =
        "-progress pipe:1 -re -f lavfi -i testsrc=size=320x240:rate=1/10 -c:v libx264 -f null -";
    let (still, look) = stands_still(args, true, Duration::from_secs(60)).await;
    assert!(still, "{look}");
}

/// An encode that says nothing.
#[tokio::test]
#[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn a_real_ffmpeg_that_encodes_never_stands_still() {
    let args = "-f lavfi -i testsrc2=size=1280x720:rate=60 -c:v libx264 -threads 2 -f null -";
    let (still, look) = stands_still(args, true, LIMIT * 4).await;
    assert!(!still, "{look}");
}

/// No CPU and no bytes, as with a drive that takes minutes over one write.
/// Windows only: Linux doesn't tell such a wait from the others.
#[cfg(windows)]
#[tokio::test]
#[ignore = "needs an FFmpeg with libx264: DODSTUDIO_TEST_FFMPEG, else ffmpeg on PATH"]
async fn a_real_ffmpeg_that_waits_to_write_never_stands_still() {
    let args = "-f lavfi -i testsrc=size=320x240:rate=60 -c:v rawvideo -f nut pipe:1";
    let (still, look) = stands_still(args, false, LIMIT * 4).await;
    assert!(!still, "{look}");
}
