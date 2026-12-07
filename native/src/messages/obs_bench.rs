//! Why the OBS benchmark can't read a video's frame differences
//! (`obs/bench.rs`).

use std::fmt::Display;

/// FFmpeg's output pipe was not there to read.
pub fn ffmpeg_gave_no_output() -> String {
    "FFmpeg gave no output to read".to_string()
}

/// FFmpeg did not finish reading the sound in time.
pub fn ffmpeg_took_too_long_for_sound(video: impl Display) -> String {
    format!("FFmpeg took too long to read the sound of {video}")
}

/// FFmpeg did not finish reading the video in time.
pub fn ffmpeg_took_too_long(secs: u64, video: impl Display) -> String {
    format!("FFmpeg took over {secs} s to read {video}")
}

/// FFmpeg's output stream broke.
pub fn ffmpeg_output_unreadable(err: impl Display) -> String {
    format!("reading FFmpeg's output: {err}")
}

/// FFmpeg exited with an error before giving any frame.
pub fn ffmpeg_could_not_read(video: impl Display, why: &str) -> String {
    format!("FFmpeg could not read {video}: {why}")
}
