//! Whether an FFmpeg can encode what a batch is about to record (#1863).
//!
//! A codec that runs on the graphics card can fail on a PC with no such card,
//! an old driver, an FFmpeg built without it, or a picture size it refuses.
//! HLAE starts its FFmpeg only as a clip records, so without asking first the
//! batch would run to its end and leave takes with no picture.

use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Longest the test may take: it is about a second on a cold graphics card.
const TIMEOUT: Duration = Duration::from_secs(20);
/// Frames sent. A few, so an encoder that only fails once it has buffered
/// some still says so.
const FRAMES: usize = 4;

/// Encodes a few black frames with `codec_args` the way HLAE pipes them (raw
/// `bgr24` on stdin, `AfxHookGoldSrc/filming.cpp`) and throws the result away.
/// `Err` holds FFmpeg's own first line about it, or why it could not be asked.
pub fn can_encode(
    ffmpeg: &Path,
    codec_args: &str,
    width: i32,
    height: i32,
    fps: i32,
) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-f", "rawvideo"])
        .args(["-pixel_format", "bgr24", "-framerate", &fps.to_string()])
        .args(["-video_size", &format!("{width}x{height}"), "-i", "pipe:0"])
        .args(["-vf", "setsar=sar=1/1,vflip"])
        .args(codec_args.split_whitespace())
        .args(["-f", "null", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::sys::CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| crate::messages::could_not_run(ffmpeg.display(), e))?;
    let frame = vec![0u8; width.max(0) as usize * height.max(0) as usize * 3];
    // Written on a thread of its own: an FFmpeg that hangs without reading
    // would otherwise hold this one past the timeout. One that gives up early
    // breaks the pipe, and what it said about it is read below.
    if let Some(mut stdin) = child.stdin.take() {
        std::thread::spawn(move || {
            for _ in 0..FRAMES {
                if stdin.write_all(&frame).is_err() {
                    return;
                }
            }
        });
    }
    let said = first_line_of_stderr(&mut child);
    match wait(&mut child) {
        Some(true) => Ok(()),
        Some(false) => Err(said()),
        None => Err(crate::messages::encoder_test_timed_out(TIMEOUT.as_secs())),
    }
}

/// Whether the child ended well, or `None` when it was stopped at [`TIMEOUT`].
fn wait(child: &mut Child) -> Option<bool> {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.success()),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Starts reading the child's stderr, so a full pipe can't stall it, and
/// returns what gives its first line once it has ended.
fn first_line_of_stderr(child: &mut Child) -> impl FnOnce() -> String + use<> {
    let reader = child.stderr.take().map(|mut stderr| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut bytes = Vec::new();
            let _ = stderr.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).into_owned()
        })
    });
    move || {
        let text = reader.and_then(|r| r.join().ok()).unwrap_or_default();
        text.lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or(crate::messages::FFMPEG_GAVE_NO_REASON)
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_encoder_the_ffmpeg_has_passes() {
        let Some(ffmpeg) = crate::test_support::test_ffmpeg() else {
            return;
        };
        let codec = crate::patch::CaptureCodec::UtVideo.args();
        assert_eq!(can_encode(&ffmpeg, codec, 320, 180, 300), Ok(()));
    }

    #[test]
    fn an_encoder_it_does_not_have_says_why() {
        let Some(ffmpeg) = crate::test_support::test_ffmpeg() else {
            return;
        };
        let err = can_encode(&ffmpeg, "-c:v no_such_encoder", 320, 180, 300).unwrap_err();
        assert!(err.contains("no_such_encoder"), "{err}");
    }

    #[test]
    fn a_program_that_is_not_there_is_an_error() {
        let missing = Path::new("no-such-folder/ffmpeg.exe");
        assert!(can_encode(missing, "-c:v utvideo", 320, 180, 300).is_err());
    }
}
