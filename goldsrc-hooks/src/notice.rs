//! A problem the player should know of (#1602) goes on the Problems tab of
//! the DoD Studio window, not only in the console among everything else.
//! `ds_ui_show_problems 1` also shows it on the screen for a few seconds.
//!
//! ## What is a problem
//!
//! Something was refused, a setting or a feature can't work here, a demo or
//! one of the player's files can't be used, or a batch lost something. The
//! site that says so picks how:
//!
//! - [`warn`]: a problem the hook finds on its own. The console gets it as a
//!   notice (`commands::console_notice`), Studio is told, and the tab lists
//!   it.
//! - [`tell`]: the same, for a site that prints its own console line.
//! - [`note`]: the tab alone (and the screen, when that is on), for a site
//!   whose console line is a reply and which Studio has no use for (a button
//!   in the DoD Studio window that did nothing), or that has told Studio
//!   itself.
//! - [`note_shown`]: the tab alone, for one the screen has just said in some
//!   other way (a centre print).
//!
//! Everything else stays in the console: replies to typed commands, status
//! listings, news that needs nothing done (a demo's load time, a batch
//! holding), and what the game already shows some other way (the review's
//! own box and tab, a refused `_restart`, which opens the console).
//!
//! One about a demo names it ([`Said::of_demo`]), and the same one of two
//! demos is two problems.
//!
//! ## The tab
//!
//! `notice/list.rs` keeps the lines, `studio_panel/hook/problems_tab.rs` puts
//! them on the tab and the number of new ones in its name. The window never
//! opens for one.
//!
//! ## Never in a clip
//!
//! The notices on the screen are drawn by this module in each frame's
//! `HUD_Redraw`, never posted to a text of the engine's or the client's that
//! would keep them up by itself. So a frame with no call to draw has no
//! notice in it, whatever its age or fade, and [`draw`] makes none unless
//! `capturing::clear` says that nothing is being captured, nor could be
//! unseen. What a capture holds back is shown after it, for its whole time.
//!
//! ## Studio
//!
//! While Studio reads the events pipe, which it does for a whole batch, a
//! problem also goes to it as [`LABEL`], for the activity log and the Capture
//! page (`native`'s `capture_engine/markers/game_problem.rs`): each once
//! per connection, since a batch can meet the same one in every demo. One
//! said with no reader waits [`READER_WAIT`] for one and no longer, or the
//! next batch would get this game's old ones.

mod draw;
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the window that reads it is 32-bit only")
)]
mod list;
mod queue;
mod said;

#[cfg(any(test, target_arch = "x86"))]
pub(crate) use list::KEPT_MAX as PROBLEMS_KEPT;
pub(crate) use said::Said;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use lock_recover::lock_or_recover;

use crate::names::console_name;
use crate::setting::Setting;

pub static SETTING: Setting = Setting::new(console_name!("ui_show_problems"), false);

/// The label of a problem's line on the events pipe, a tab before the text.
/// Studio's parser reads it out of this file in its test.
const LABEL: &str = "GAME_PROBLEM";

/// How long a problem said with no reader waits for one: a game Studio has
/// just started says some before Studio has found its pipe. Longer, and a
/// batch would be told of what came up before it.
const READER_WAIT: Duration = Duration::from_secs(30);

/// Whether `line`, off the events pipe, tells of a problem.
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the pipe is 32-bit only")
)]
pub(crate) fn is_problem_line(line: &str) -> bool {
    line.strip_prefix(crate::events::TAG)
        .and_then(|rest| rest.trim_start().strip_prefix(LABEL))
        .is_some_and(|rest| rest.starts_with('\t'))
}

/// The notices. Only the engine's thread takes this.
static QUEUE: Mutex<queue::Queue> = Mutex::new(queue::Queue::new());
/// What the Problems tab lists. Only the engine's thread takes this.
static LIST: Mutex<list::List> = Mutex::new(list::List::new());
/// What Studio has been told since it began to read the pipe. Only the
/// engine's thread takes this.
static TOLD: Mutex<Told> = Mutex::new(Told::new());

/// Says `text`, a problem the hook found on its own, in the console, to a
/// listening Studio and on the Problems tab. On the engine's thread.
pub(crate) fn warn(problem: impl Into<Said>) {
    let said = problem.into();
    crate::commands::console_notice(&format!("{}\n", said.text));
    tell(said);
}

/// Says `text` to a listening Studio and on the Problems tab: the console line
/// is the caller's own. On the engine's thread.
pub(crate) fn tell(problem: impl Into<Said>) {
    let said = problem.into();
    let connected = crate::events::studio_connected();
    let label = lock_or_recover(&TOLD).say(&said, connected, Instant::now());
    if let Some(label) = label {
        crate::events::send(&label);
    }
    note(said);
}

/// Lists `text` on the Problems tab, and shows it on the screen when that is
/// on and nothing is being captured. On the engine's thread.
pub(crate) fn note(problem: impl Into<Said>) {
    let said = problem.into();
    if SETTING.on() {
        lock_or_recover(&QUEUE).add(&said, Instant::now());
    }
    note_shown(said);
}

/// Lists `text` on the Problems tab only: the screen has said it already. On
/// the engine's thread.
pub(crate) fn note_shown(problem: impl Into<Said>) {
    lock_or_recover(&LIST).add(problem.into(), crate::debug::clock_text());
}

/// The Problems tab's text, its version, and how many of its lines are new.
#[cfg(target_arch = "x86")]
pub(crate) fn problems_text() -> String {
    lock_or_recover(&LIST).text()
}

#[cfg(target_arch = "x86")]
pub(crate) fn problems_version() -> u32 {
    lock_or_recover(&LIST).version()
}

#[cfg(target_arch = "x86")]
pub(crate) fn new_problems() -> usize {
    lock_or_recover(&LIST).new_count()
}

/// The player has the Problems tab open.
#[cfg(target_arch = "x86")]
pub(crate) fn tab_seen() {
    lock_or_recover(&LIST).seen();
}

/// The Problems tab's Clear button.
#[cfg(target_arch = "x86")]
pub(crate) fn clear_problems() {
    lock_or_recover(&LIST).clear();
}

/// What Studio has been told, and what waits for it to listen.
#[derive(Debug)]
struct Told {
    /// Said since the reader connected.
    sent: Vec<Said>,
    /// Said with no reader, and when.
    waiting: Vec<(Instant, Said)>,
}

impl Told {
    const fn new() -> Self {
        Self {
            sent: Vec::new(),
            waiting: Vec::new(),
        }
    }

    /// The line that tells a `connected` Studio of `said`, the first time
    /// only; with no reader it waits for one.
    fn say(&mut self, said: &Said, connected: bool, now: Instant) -> Option<String> {
        if !connected {
            self.waiting.retain(|(_, s)| s != said);
            self.waiting.push((now, said.clone()));
            return None;
        }
        if self.sent.contains(said) {
            return None;
        }
        self.sent.push(said.clone());
        let text = &said.text;
        Some(format!("{LABEL}\t{text}"))
    }

    /// Each frame: the lines for a reader that has come, of what has waited
    /// no longer than [`READER_WAIT`].
    fn look(&mut self, connected: bool, now: Instant) -> Vec<String> {
        self.waiting
            .retain(|(at, _)| now.saturating_duration_since(*at) < READER_WAIT);
        if !connected {
            self.sent.clear();
            return Vec::new();
        }
        std::mem::take(&mut self.waiting)
            .into_iter()
            .filter_map(|(_, said)| self.say(&said, true, now))
            .collect()
    }
}

/// Says why a button or key of the window `name` opens did nothing: in the
/// console, as the reply to it, and on the Problems tab.
#[cfg(target_arch = "x86")]
pub(crate) fn press_failed(name: &str, why: &str) {
    crate::commands::console_print(&format!("{name}: {why}\n"));
    note(why);
}

/// [`press_failed`] for one about the demo a list has as `demo`.
#[cfg(target_arch = "x86")]
pub(crate) fn press_failed_on(name: &str, demo: &str, why: &str) {
    crate::commands::console_print(&format!("{name}: {demo}: {why}\n"));
    note(Said::of_demo(Some(demo), why));
}

/// Every frame, on the engine's thread.
pub fn poll() {
    let connected = crate::events::studio_connected();
    let labels = lock_or_recover(&TOLD).look(connected, Instant::now());
    for label in &labels {
        crate::events::send(label);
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

/// A `ds_debug_status` line for notices on the screen that can't show, or
/// `None` while they can or are off.
pub fn status_line() -> Option<String> {
    let waiting = lock_or_recover(&QUEUE).len();
    status(SETTING.on(), crate::capturing::why_not(), waiting)
}

/// [`status_line`] with the setting `on`, nothing shown because of
/// `why_not`, and `waiting` notices to show.
fn status(on: bool, why_not: Option<&str>, waiting: usize) -> Option<String> {
    let name = SETTING.name;
    why_not
        .filter(|_| on)
        .map(|why| format!("{name} = 1 but nothing shows now, {waiting} waiting: {why}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A batch meets the same `gl_max_size` in every demo: one line in the
    /// log, not one per demo.
    #[test]
    fn studio_is_told_of_a_problem_once() {
        let (mut told, now) = (Told::new(), Instant::now());
        assert_eq!(
            told.say(&"a b".into(), true, now).as_deref(),
            Some("GAME_PROBLEM\ta b")
        );
        assert_eq!(told.say(&"a b".into(), true, now), None);
        assert!(told.say(&"c".into(), true, now).is_some());
        // The next reader is told again.
        assert!(told.look(false, now).is_empty());
        assert!(told.say(&"a b".into(), true, now).is_some());
    }

    /// A game Studio starts says its first problems before Studio listens.
    #[test]
    fn a_problem_said_just_before_studio_listens_reaches_it() {
        let (mut told, now) = (Told::new(), Instant::now());
        let later = now + READER_WAIT / 2;
        assert_eq!(told.say(&"old".into(), false, now), None);
        assert_eq!(told.say(&"new".into(), false, later), None);
        assert_eq!(told.say(&"new".into(), false, later), None);
        assert!(told.look(false, later).is_empty());
        let heard = now + READER_WAIT;
        assert_eq!(told.look(true, heard), ["GAME_PROBLEM\tnew"]);
        assert!(told.look(true, heard).is_empty());
        assert_eq!(told.say(&"new".into(), true, heard), None);
        // Each frame hands them on.
        let own = include_str!("notice.rs").split("mod tests").next().unwrap();
        let (_, poll) = own.split_once("pub fn poll() {").unwrap();
        let looked = poll.find(".look(connected, Instant::now());").unwrap();
        assert!(looked < poll.find("crate::events::send(label);").unwrap());
    }

    #[test]
    fn the_status_says_why_nothing_shows() {
        assert_eq!(status(true, None, 2), None);
        assert_eq!(status(false, Some("HLAE records"), 0), None);
        let held = status(true, Some("HLAE records"), 2).unwrap();
        assert!(held.ends_with("2 waiting: HLAE records"), "{held}");
    }

    /// The label is a marker of its own on the pipe, tabs and all.
    #[test]
    fn a_problem_goes_over_the_pipe_whole() {
        let label = Told::new()
            .say(&"Spray a.png not used\n".into(), true, Instant::now())
            .unwrap();
        assert_eq!(
            crate::events::wire_line(&label).as_deref(),
            Some("[dod-studio] GAME_PROBLEM\tSpray a.png not used")
        );
        assert!(is_problem_line(
            "[dod-studio] GAME_PROBLEM\tSpray a.png not used"
        ));
        assert!(!is_problem_line(
            "[dod-studio] BATCH_PROBLEM\tdemo 1 of 1 skipped: x"
        ));
        assert!(!is_problem_line("[dod-studio] GAME_FROZEN\t20.0"));
    }

    /// Each file with a problem about a demo hands it over with the demo.
    #[test]
    fn a_line_about_a_demo_names_it() {
        for (file, source) in [
            ("batch.rs", include_str!("batch.rs")),
            ("deathmsg.rs", include_str!("deathmsg.rs")),
            ("deathmsg/replace.rs", include_str!("deathmsg/replace.rs")),
            ("demo_damage.rs", include_str!("demo_damage.rs")),
            ("demo_list_folders.rs", include_str!("demo_list_folders.rs")),
            ("forcehltv_now.rs", include_str!("forcehltv_now.rs")),
            ("old_protocol.rs", include_str!("old_protocol.rs")),
        ] {
            assert_eq!(source.matches("Said::of_demo(").count(), 1, "{file}");
        }
        let demos_tab = include_str!("studio_panel/hook/demos_tab.rs");
        assert_eq!(demos_tab.matches("press_failed_on(").count(), 1);
    }

    /// The tab's count stands for what the player hasn't seen, and ESC hides
    /// the menu around the window with the window's own flag left set.
    #[test]
    fn a_problem_is_seen_only_while_the_tab_can_be() {
        let tab = include_str!("studio_panel/hook/problems_tab.rs");
        let (before, _) = tab.split_once("crate::notice::tab_seen();").unwrap();
        assert!(before.trim_end().ends_with("if vgui.shown(page) {"));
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
