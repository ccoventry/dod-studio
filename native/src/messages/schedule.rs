// messages/schedule.rs
// Activity-log notes of the schedule builder (`patch/builder/schedule.rs`,
// #237). Each function returns the line only; the caller writes it to the log.

use std::fmt::Display;

/// A Scheduled Command that lands while playback is fast-forwarding.
#[expect(
    clippy::too_many_arguments,
    reason = "the note has eight moving parts, each a different clause of one sentence"
)]
pub fn runs_during_fast_forward(
    command: impl Display,
    relation: impl Display,
    offset: f32,
    direction: impl Display,
    target_tick: i32,
    where_: impl Display,
    host_framerate: impl Display,
    fix: impl Display,
) -> String {
    format!(
        "ℹ️ **Scheduled command runs during fast-forward** — `{command}` is set {relation} {offset:.1}s \
         {direction} the highlight, which lands at tick {target_tick}, {where_}. Setting a cvar there is \
         usually fine — it simply takes effect early. It is worth checking only \
         for commands that depend on playback running at real speed: anything \
         touching sound, recording, or rendering, since the engine is at \
         `host_framerate {host_framerate}`, drawing nothing, with its audio buffers unflushed. \
         To have it run at normal speed instead, {fix}."
    )
}

/// A Scheduled Command set past the demo's last frame, where the patcher
/// cannot write it (#1192).
pub fn set_past_the_demos_end(
    command: impl Display,
    offset: f32,
    direction: impl Display,
    highlight_frame: impl Display,
    demo: impl Display,
    last_frame: impl Display,
) -> String {
    format!(
        "⚠️ **Scheduled command not written:** `{command}` was set {offset:.1}s {direction} the highlight at frame {highlight_frame}, \
         which is past the end of `{demo}` (it ends at frame {last_frame}). The highlights match the file; \
         shorten the offset to have it run."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fast_forward_note_keeps_its_wording() {
        assert_eq!(
            runs_during_fast_forward(
                "say hi",
                "before",
                2.0,
                "after",
                120,
                "after the post-roll ends",
                1000,
                "raise it"
            ),
            "ℹ️ **Scheduled command runs during fast-forward** — `say hi` is set before 2.0s after the highlight, which lands at tick 120, after the post-roll ends. Setting a cvar there is usually fine — it simply takes effect early. It is worth checking only for commands that depend on playback running at real speed: anything touching sound, recording, or rendering, since the engine is at `host_framerate 1000`, drawing nothing, with its audio buffers unflushed. To have it run at normal speed instead, raise it."
        );
    }

    #[test]
    fn the_past_the_end_note_keeps_its_wording() {
        assert_eq!(
            set_past_the_demos_end("echo late", 40.0, "after", 900, "a.dem", 1000),
            "⚠️ **Scheduled command not written:** `echo late` was set 40.0s after the highlight at frame 900, which is past the end of `a.dem` (it ends at frame 1000). The highlights match the file; shorten the offset to have it run."
        );
    }
}
