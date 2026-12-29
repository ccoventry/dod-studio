//! `ds_ui_show_problems` (#1602): a problem the player should know of is
//! shown on the screen for a few seconds, not only in the console, which is
//! closed while someone watches a demo.
//!
//! ## What is a problem
//!
//! Something was refused, a setting or a feature can't work here, a demo or
//! one of the player's files can't be used, or a batch lost something. The
//! site that says so picks how:
//!
//! - [`warn`]: a problem the hook finds on its own. The console gets it as a
//!   notice (`commands::console_notice`), Studio is told, and the screen
//!   shows it.
//! - [`tell`]: the same, for a site that prints its own console line.
//! - [`on_screen`]: the screen alone, for a site whose console line is a
//!   reply and which Studio has no use for (a button in the DoD Studio
//!   window that did nothing), or that has told Studio itself.
//!
//! Everything else stays in the console: replies to typed commands, status
//! listings, news that needs nothing done (a demo's load time, a batch
//! holding), and what the game already shows some other way (the review's
//! own box and tab, a refused `_restart`, which opens the console).
//!
//! ## Never in a clip
//!
//! The notices are drawn by this module in each frame's `HUD_Redraw`, never
//! posted to a text of the engine's or the client's that would keep them up
//! by itself. So a frame with no call to draw has no notice in it, whatever
//! its age or fade, and [`draw`] makes none unless `capturing::clear` says
//! that nothing is being captured, nor could be unseen. What a capture holds
//! back is shown after it, for its whole time.
//!
//! ## Studio
//!
//! While Studio reads the events pipe, which it does for a whole batch, a
//! problem also goes to it as [`LABEL`], for the activity log and the Capture
//! page (`native`'s `capture_engine/markers/game_problem.rs`): each once
//! per connection, since a batch can meet the same one in every demo. With
//! no reader nothing is queued, or the next batch would get this game's old
//! ones.

mod draw;
mod queue;

use std::sync::Mutex;
use std::time::Instant;

use lock_recover::lock_or_recover;

use crate::names::console_name;
use crate::setting::Setting;

pub static SETTING: Setting = Setting::new(console_name!("ui_show_problems"), true);

/// The label of a problem's line on the events pipe, a tab before the text.
/// Studio's parser reads it out of this file in its test.
const LABEL: &str = "GAME_PROBLEM";

/// The notices. Only the engine's thread takes this.
static QUEUE: Mutex<queue::Queue> = Mutex::new(queue::Queue::new());
/// What Studio has been told since it began to read the pipe. Only the
/// engine's thread takes this.
static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Says `text`, a problem the hook found on its own, in the console, to a
/// listening Studio and on the screen. On the engine's thread.
pub(crate) fn warn(text: &str) {
    crate::commands::console_notice(&format!("{}\n", text.trim_end()));
    tell(text);
}

/// Says `text` to a listening Studio and on the screen: the console line is
/// the caller's own. On the engine's thread.
pub(crate) fn tell(text: &str) {
    if crate::events::studio_connected()
        && let Some(label) = first_time(&mut lock_or_recover(&TOLD), &one_line(text))
    {
        crate::events::send(&label);
    }
    on_screen(text);
}

/// Shows `text` on the screen only, once nothing is being captured. On the
/// engine's thread.
pub(crate) fn on_screen(text: &str) {
    if SETTING.on() {
        lock_or_recover(&QUEUE).add(&one_line(text), Instant::now());
    }
}

/// `text` on one line: a notice has one, and so has the pipe.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The line that tells Studio of `text`, the first time only.
fn first_time(told: &mut Vec<String>, text: &str) -> Option<String> {
    if told.iter().any(|t| t == text) {
        return None;
    }
    told.push(text.to_string());
    Some(format!("{LABEL}\t{text}"))
}

/// Says why a button or key of the window `name` opens did nothing: in the
/// console, as the reply to it, and on the screen, since the console is
/// another tab.
#[cfg(target_arch = "x86")]
pub(crate) fn press_failed(name: &str, why: &str) {
    crate::commands::console_print(&format!("{name}: {why}\n"));
    on_screen(why);
}

/// Every frame, on the engine's thread.
pub fn poll() {
    if !crate::events::studio_connected() {
        lock_or_recover(&TOLD).clear();
    }
    let mut queue = lock_or_recover(&QUEUE);
    if queue.is_empty() {
        return;
    }
    if !SETTING.on() {
        queue.clear();
    } else if !crate::capturing::clear() {
        queue.wait_on(Instant::now());
    }
}

/// Draws the notices over the HUD, unless the frame may be in a capture.
///
/// # Safety
///
/// On the engine's thread, inside `HUD_Redraw`.
pub(crate) unsafe fn draw() {
    let mut queue = lock_or_recover(&QUEUE);
    if !queue.is_empty() && SETTING.on() && crate::capturing::clear() {
        #[cfg(target_arch = "x86")]
        // Safety: the caller's.
        unsafe {
            draw::draw(&mut queue)
        };
        #[cfg(not(target_arch = "x86"))]
        let _ = &mut queue;
    }
}

/// A `ds_debug_status` line, or `None` while on and able to show.
pub fn status_line() -> Option<String> {
    if !SETTING.on() {
        return Some(format!(
            "{} = 0 (problems only in the console)",
            SETTING.name
        ));
    }
    crate::capturing::never_clear()
        .map(|why| format!("{} = 1 but nothing shows: {why}", SETTING.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_is_one_line() {
        assert_eq!(
            one_line("Refused `connect`:  a\n  b.\n"),
            "Refused `connect`: a b."
        );
    }

    /// A batch meets the same `gl_max_size` in every demo: one line in the
    /// log, not one per demo.
    #[test]
    fn studio_is_told_of_a_problem_once() {
        let mut told = Vec::new();
        assert_eq!(
            first_time(&mut told, "a b").as_deref(),
            Some("GAME_PROBLEM\ta b")
        );
        assert_eq!(first_time(&mut told, "a b"), None);
        assert!(first_time(&mut told, "c").is_some());
    }

    /// The label is a marker of its own on the pipe, tabs and all.
    #[test]
    fn a_problem_goes_over_the_pipe_whole() {
        let label = first_time(&mut Vec::new(), &one_line("Spray a.png not used\n")).unwrap();
        assert_eq!(
            crate::events::wire_line(&label).as_deref(),
            Some("[dod-studio] GAME_PROBLEM\tSpray a.png not used")
        );
    }

    /// With no such check first, a notice would be in every clip that is
    /// recorded while it is up.
    #[test]
    fn nothing_is_drawn_unless_the_screen_is_clear_of_captures() {
        let source = include_str!("notice.rs");
        let (_, body) = source
            .split_once("pub(crate) unsafe fn draw() {")
            .expect("draw");
        let (before, _) = body.split_once("draw::draw(").expect("the drawing");
        assert!(before.contains("&& crate::capturing::clear() {"));
        // And the only call into the engine's drawing is that one.
        let own = source.split("mod tests").next().unwrap();
        assert_eq!(own.matches("draw::draw(").count(), 1);
        let hud = include_str!("engine/client_exports.rs");
        assert_eq!(hud.matches("crate::notice::draw();").count(), 1);
    }
}
