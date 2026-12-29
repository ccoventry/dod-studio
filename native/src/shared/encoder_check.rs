//! Whether an FFmpeg can encode what a batch is about to record (#1863).
//!
//! A codec that runs on the graphics card can fail on a PC with no such card,
//! an old driver, an FFmpeg built without it, or a picture size it refuses.
//! HLAE starts its FFmpeg only as a clip records, so without asking first the
//! batch would run to its end and leave takes with no picture.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Longest the test may take: it is about a second on a cold graphics card.
const TIMEOUT: Duration = Duration::from_secs(20);
/// Longest wait for the last of stderr once FFmpeg has ended. A wrapper can
/// leave a process of its own holding the pipe open.
const STDERR_DRAIN_WAIT: Duration = Duration::from_secs(2);
/// Frames sent. A few, so an encoder that only fails once it has buffered
/// some still says so.
const FRAMES: usize = 4;

/// What a test runs: the FFmpeg, and what the batch will record with it.
pub struct EncoderTest<'a> {
    pub ffmpeg: &'a Path,
    pub codec_args: &'a str,
    pub width: i32,
    pub height: i32,
    pub fps: i32,
}

impl EncoderTest<'_> {
    /// Encodes a few black frames the way HLAE pipes them (raw `bgr24` on
    /// stdin, `AfxHookGoldSrc/filming.cpp`) and throws the result away. `Err`
    /// holds everything FFmpeg said about it, or why it could not be asked.
    pub async fn run(&self) -> Result<(), String> {
        let mut cmd = self.command();
        let mut child = crate::sys::child_job::spawn_ending_with_studio(
            &mut cmd,
            crate::messages::FFMPEG_ENCODER_TEST,
        )
        .map_err(|e| crate::messages::could_not_run(self.ffmpeg.display(), e))?;
        let mut stdin = child.stdin.take();
        let mut stderr = child.stderr.take();
        let mut said = Vec::new();
        let asked = async {
            let feed = async {
                let frame = vec![0u8; self.width.max(0) as usize * self.height.max(0) as usize * 3];
                if let Some(mut pipe) = stdin.take() {
                    for _ in 0..FRAMES {
                        // One that gives up early breaks the pipe; what it
                        // said about it is on stderr.
                        if pipe.write_all(&frame).await.is_err() {
                            break;
                        }
                    }
                }
            };
            let read = async {
                if let Some(pipe) = &mut stderr {
                    let _ = pipe.read_to_end(&mut said).await; // whatever was read is still said
                }
            };
            tokio::pin!(feed, read);
            let (mut fed_all, mut read_all) = (false, false);
            // Its end is waited for, not the pipes': a process it left behind
            // can hold both open.
            let status = loop {
                tokio::select! {
                    status = child.wait() => break status,
                    () = &mut feed, if !fed_all => fed_all = true,
                    () = &mut read, if !read_all => read_all = true,
                }
            };
            if !read_all {
                let _ = tokio::time::timeout(STDERR_DRAIN_WAIT, read).await; // the pipe may never close
            }
            status
        };
        match tokio::time::timeout(TIMEOUT, asked).await {
            Ok(Ok(status)) if status.success() => Ok(()),
            Ok(Ok(_)) => Err(said_or_nothing(&said)),
            Ok(Err(e)) => Err(crate::messages::could_not_run(self.ffmpeg.display(), e)),
            Err(_) => Err(crate::messages::encoder_test_timed_out(TIMEOUT.as_secs())),
        }
    }

    fn command(&self) -> tokio::process::Command {
        let mut cmd = tokio::process::Command::new(self.ffmpeg);
        cmd.args(["-hide_banner", "-loglevel", "error", "-f", "rawvideo"])
            .args(["-pixel_format", "bgr24"])
            .args(["-framerate", &self.fps.to_string()])
            .args(["-video_size", &format!("{}x{}", self.width, self.height)])
            .args(["-i", "pipe:0", "-vf", "setsar=sar=1/1,vflip"])
            .args(self.codec_args.split_whitespace())
            .args(["-f", "null", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(crate::sys::CREATE_NO_WINDOW);
        cmd
    }
}

fn said_or_nothing(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr).trim().to_string();
    if text.is_empty() {
        crate::messages::FFMPEG_GAVE_NO_REASON.to_string()
    } else {
        text
    }
}

/// The part of what FFmpeg said that a message has room for: the encoder's
/// own lines (`[hevc_nvenc @ 000001...] ...`) without that prefix, two at
/// most, as an old driver's second line names the version to install. Its first
/// line when no encoder spoke.
pub fn in_short(said: &str) -> String {
    let lines = || said.lines().map(str::trim).filter(|l| !l.is_empty());
    let from_encoder: Vec<&str> = lines()
        .filter_map(|line| line.strip_prefix('[')?.split_once("] "))
        .map(|(_, text)| text)
        .take(2)
        .collect();
    if from_encoder.is_empty() {
        lines().next().unwrap_or_default().to_string()
    } else {
        from_encoder.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn test_with(ffmpeg: &Path, codec_args: &str) -> Result<(), String> {
        let test = EncoderTest {
            ffmpeg,
            codec_args,
            width: 320,
            height: 180,
            fps: 300,
        };
        test.run().await
    }

    #[tokio::test]
    async fn an_encoder_the_ffmpeg_has_passes() {
        let Some(ffmpeg) = crate::test_support::test_ffmpeg() else {
            return;
        };
        let codec = crate::patch::CaptureCodec::UtVideo.args();
        assert_eq!(test_with(&ffmpeg, codec).await, Ok(()));
    }

    #[tokio::test]
    async fn an_encoder_it_does_not_have_says_why() {
        let Some(ffmpeg) = crate::test_support::test_ffmpeg() else {
            return;
        };
        let err = test_with(&ffmpeg, "-c:v no_such_encoder")
            .await
            .unwrap_err();
        assert!(err.contains("no_such_encoder"), "{err}");
    }

    #[tokio::test]
    async fn a_program_that_is_not_there_is_an_error() {
        let missing = Path::new("no-such-folder/ffmpeg.exe");
        assert!(test_with(missing, "-c:v utvideo").await.is_err());
    }

    /// A wrapper around FFmpeg that fails at once and leaves a process holding
    /// its pipes answers with its reason, not after [`TIMEOUT`].
    #[tokio::test]
    async fn a_process_left_behind_does_not_hold_up_the_answer() {
        let dir = crate::test_support::Scratch::new("encoder_check_left_behind");
        #[cfg(windows)]
        let (name, script) = (
            "ffmpeg.bat",
            "@echo off\r\nstart /b ping -n 15 127.0.0.1 >nul\r\necho no such card 1>&2\r\nexit /b 1\r\n",
        );
        #[cfg(not(windows))]
        let (name, script) = (
            "ffmpeg.sh",
            "#!/bin/sh\nsleep 14 <&0 &\necho no such card >&2\nexit 1\n",
        );
        let program = dir.join(name);
        std::fs::write(&program, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let started = std::time::Instant::now();
        let said = test_with(&program, "-c:v utvideo").await.unwrap_err();
        assert!(said.contains("no such card"), "{said}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// FFmpeg's own words for a driver too old for its NVENC: the second line
    /// is the one that helps.
    #[test]
    fn a_message_gives_the_encoders_own_lines() {
        let said = "[hevc_nvenc @ 0000021a] Driver does not support the required nvenc API version. Required: 13.0 Found: 12.1\n\
                    [hevc_nvenc @ 0000021a] The minimum required Nvidia driver for nvenc is 570.0 or newer\n\
                    [vost#0:0/hevc_nvenc @ 0000021b] Error while opening encoder\n";
        assert_eq!(
            in_short(said),
            "Driver does not support the required nvenc API version. Required: 13.0 Found: 12.1 The minimum required Nvidia driver for nvenc is 570.0 or newer"
        );
        assert_eq!(
            in_short("\nUnknown encoder 'hevc_nvenc'\nmore\n"),
            "Unknown encoder 'hevc_nvenc'"
        );
    }
}
