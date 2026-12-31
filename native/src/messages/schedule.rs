// messages/schedule.rs
// Activity-log notes of the schedule builder (`patch/builder/schedule.rs`,
// #237). Each function returns the line only; the caller writes it to the log.

use std::fmt::Display;

/// Where such a command lands ([`runs_during_fast_forward`]'s `where_`).
pub const BEFORE_REAL_TIME: &str = "before playback drops back to real time";
pub const AFTER_THE_POST_ROLL: &str = "after the post-roll ends and fast-forward resumes";

/// Its advice, for a command before the highlight: `secs` is the Start Lead
/// and the Pre-roll together.
pub fn keep_inside_the_pre_roll(secs: f32) -> String {
    format!(
        "keep the offset under {secs:.1}s (the Start Lead and the Pre-roll), or raise the Pre-roll"
    )
}

/// And for one after it: the Stop Trail and the Post-roll together.
pub fn keep_inside_the_post_roll(secs: f32) -> String {
    format!(
        "keep the offset under {secs:.1}s (the Stop Trail and the Post-roll), or raise the Post-roll"
    )
}

/// A Scheduled Command that lands while playback is fast-forwarding, `offset`
/// seconds `direction` (before or after) the highlight.
pub fn runs_during_fast_forward(
    command: impl Display,
    offset: f32,
    direction: impl Display,
    target_tick: i32,
    where_: impl Display,
    host_framerate: impl Display,
    fix: impl Display,
) -> String {
    format!(
        "ℹ️ **Scheduled command runs during fast-forward** — `{command}` is set {offset:.1}s \
         {direction} the highlight, which lands at tick {target_tick}, {where_}. Setting a cvar there is \
         usually fine — it simply takes effect early. It is worth checking only \
         for commands that depend on playback running at real speed: anything \
         touching sound, recording, or rendering, since the engine is at \
         `host_framerate {host_framerate}`, drawing nothing, with its audio buffers unflushed. \
         To have it run at normal speed instead, {fix}."
    )
}

/// A Scheduled Command later than a demo's last clip holds the demo:
/// `held` seconds after the last kill (Stop Trail plus Post-roll) the batch
/// is on its way to the next demo.
pub fn never_runs_after_the_last_clip(command: impl Display, offset: f32, held: f32) -> String {
    format!(
        "⚠️ **Scheduled command never runs after a demo's last clip** — `{command}` is set \
         {offset:.1}s after the highlight, but the batch leaves the demo {held:.1}s after the last \
         kill, once the Stop Trail and the Post-roll have played. To have it run, keep the offset \
         to {held:.1}s or less, or raise the Post-roll."
    )
}

/// [`never_runs_after_the_last_clip`] for a last clip that the demo's end cuts
/// short: only a shorter offset helps there. `held` is rounded down to the
/// tenth shown, so the offset advised is one that runs.
pub fn never_runs_past_the_demos_end(command: impl Display, offset: f32, held: f32) -> String {
    let held = (held * 10.0).floor() / 10.0;
    format!(
        "⚠️ **Scheduled command never runs after a demo's last clip** — `{command}` is set \
         {offset:.1}s after the highlight, but the demo ends just over {held:.1}s after the last \
         kill. To have it run, keep the offset to {held:.1}s or less."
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
    fn the_never_runs_note_keeps_its_wording() {
        assert_eq!(
            never_runs_after_the_last_clip("r_drawviewmodel 1", 8.0, 6.0),
            "⚠️ **Scheduled command never runs after a demo's last clip** — `r_drawviewmodel 1` \
             is set 8.0s after the highlight, but the batch leaves the demo 6.0s after the last \
             kill, once the Stop Trail and the Post-roll have played. To have it run, keep the \
             offset to 6.0s or less, or raise the Post-roll."
        );
    }

    #[test]
    fn the_note_for_a_clip_cut_at_the_demos_end_advises_an_offset_that_runs() {
        assert_eq!(
            never_runs_past_the_demos_end("r_drawviewmodel 1", 3.0, 2.97),
            "⚠️ **Scheduled command never runs after a demo's last clip** — `r_drawviewmodel 1` \
             is set 3.0s after the highlight, but the demo ends just over 2.9s after the last \
             kill. To have it run, keep the offset to 2.9s or less."
        );
    }

    #[test]
    fn the_fast_forward_note_keeps_its_wording() {
        assert_eq!(
            runs_during_fast_forward(
                "say hi",
                2.0,
                "after",
                120,
                "after the post-roll ends",
                1000,
                "raise it"
            ),
            "ℹ️ **Scheduled command runs during fast-forward** — `say hi` is set 2.0s after the highlight, which lands at tick 120, after the post-roll ends. Setting a cvar there is usually fine — it simply takes effect early. It is worth checking only for commands that depend on playback running at real speed: anything touching sound, recording, or rendering, since the engine is at `host_framerate 1000`, drawing nothing, with its audio buffers unflushed. To have it run at normal speed instead, raise it."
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
