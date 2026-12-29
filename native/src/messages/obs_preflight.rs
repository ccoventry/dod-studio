//! What the check before an OBS capture warns about in OBS's own settings
//! (`obs/client.rs`), logged by `obs/session.rs` (#237).

use std::fmt::Display;

/// Sizes are width, then height, in pixels.
pub fn canvas_not_the_games_size(
    (canvas_width, canvas_height): (i64, i64),
    (game_width, game_height): (impl Display, impl Display),
) -> String {
    format!(
        "OBS canvas is {canvas_width}x{canvas_height} but the game renders at \
         {game_width}x{game_height}. The capture is scaled onto the canvas and scaled \
         again to the output, which throws away detail for nothing. Set Settings -> \
         Video -> Base (Canvas) Resolution to {game_width}x{game_height}."
    )
}

pub fn output_not_the_canvas_size(
    (output_width, output_height): (i64, i64),
    (canvas_width, canvas_height): (i64, i64),
) -> String {
    format!(
        "OBS output is {output_width}x{output_height} against a {canvas_width}x{canvas_height} \
         canvas, so every frame is rescaled. Matching them avoids it."
    )
}

pub fn low_frame_rate(fps: f64) -> String {
    format!(
        "OBS output is {fps:.0} fps. On this path OBS's rate is the clip's rate — \
         HLAE's capture FPS does not apply — so 60 is usually the sensible floor."
    )
}

pub const STREAMING: &str = "OBS is streaming. Driving its recorder during a live stream is not \
    something dod-studio should do uninvited; stop the stream or use a different capture mode.";

pub const CUSTOM_FFMPEG_OUTPUT: &str = "OBS is in Custom Output (FFmpeg) mode. Per-block routing \
    does not work there — `SetRecordDirectory` only steers the standard output, measured — so \
    every block would be written to the same path. Switch Output -> Recording back to Standard \
    for this capture mode.";

pub fn plain_container(container: impl Display) -> String {
    format!(
        "OBS is recording to {container}. If OBS is killed mid-batch that block is \
         recoverable but cut short, with its last moment damaged. MKV or hybrid MP4 \
         lose nothing instead — dod-studio keeps whatever container OBS wrote."
    )
}

pub const FILE_SPLITTING: &str = "OBS has automatic file splitting enabled. Any block long enough \
    to split would keep only its final piece. Turn it off in Output -> Recording.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_obs_settings_warnings_keep_their_wording() {
        assert_eq!(
            canvas_not_the_games_size((1920, 1080), (1280, 720)),
            "OBS canvas is 1920x1080 but the game renders at 1280x720. The capture is scaled onto the canvas and scaled again to the output, which throws away detail for nothing. Set Settings -> Video -> Base (Canvas) Resolution to 1280x720."
        );
        assert_eq!(
            output_not_the_canvas_size((1280, 720), (1920, 1080)),
            "OBS output is 1280x720 against a 1920x1080 canvas, so every frame is rescaled. Matching them avoids it."
        );
        assert_eq!(
            low_frame_rate(29.97),
            "OBS output is 30 fps. On this path OBS's rate is the clip's rate — HLAE's capture FPS does not apply — so 60 is usually the sensible floor."
        );
        assert_eq!(
            STREAMING,
            "OBS is streaming. Driving its recorder during a live stream is not something dod-studio should do uninvited; stop the stream or use a different capture mode."
        );
        assert_eq!(
            CUSTOM_FFMPEG_OUTPUT,
            "OBS is in Custom Output (FFmpeg) mode. Per-block routing does not work there — `SetRecordDirectory` only steers the standard output, measured — so every block would be written to the same path. Switch Output -> Recording back to Standard for this capture mode."
        );
        assert_eq!(
            plain_container("mp4"),
            "OBS is recording to mp4. If OBS is killed mid-batch that block is recoverable but cut short, with its last moment damaged. MKV or hybrid MP4 lose nothing instead — dod-studio keeps whatever container OBS wrote."
        );
        assert_eq!(
            FILE_SPLITTING,
            "OBS has automatic file splitting enabled. Any block long enough to split would keep only its final piece. Turn it off in Output -> Recording."
        );
    }
}
