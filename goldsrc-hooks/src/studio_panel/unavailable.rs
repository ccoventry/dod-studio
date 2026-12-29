//! When the DoD Studio window can't open for the whole session: GameUI.dll
//! is a build its offsets were never checked against, so building the window
//! would call into code at the wrong addresses. The ways into the window
//! then leave the game's own windows in use: the console key keeps the stock
//! console up and `viewdemo` the stock VCR bar. The reason is said once, in
//! the console and the hook log, not at every key press (#1567). The console
//! is hidden only once the window is known to open, and shown again if the
//! Console tab still fails, so the key never leaves a player without one.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};

/// How many times a way into the window has met an install it can't open on.
static TIMES: AtomicU32 = AtomicU32::new(0);

thread_local! {
    /// The last reason the Console tab failed after the console was hidden,
    /// as logged: a failure that repeats at every press is said once.
    static LAST_BACK: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// What a way into the window says when the window can't open on this
/// install.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Said {
    /// The first time this session: the whole line, printed and logged.
    First(String),
    /// Every later time, with how many times it has come up in all.
    Again(u32),
}

/// What to say the `nth` time (from 0) a way into the window (`way`, what it
/// did instead) meets an install it can't open on, for reason `why`.
fn said(nth: u32, way: &str, why: &str) -> Said {
    if nth > 0 {
        return Said::Again(nth.saturating_add(1));
    }
    Said::First(format!(
        "{way} -- the DoD Studio window can't open on this install ({why}). \
         The console key opens the game's own console and viewdemo its own VCR bar; \
         this is said once a session"
    ))
}

/// The console line for the first time's text, `line`: a notice, tagged
/// `[DoD Studio]`, when the console key or `viewdemo` met the install on its
/// own; as it is when it answers `ds_ui_panel`, a command the player typed
/// (`reply`), whose later lines carry no tag either.
pub(super) fn first_line(line: &str, reply: bool) -> String {
    let line = format!("{line}\n");
    if reply {
        line
    } else {
        crate::commands::notice_line(&line)
    }
}

/// Counts one more meeting, logs the line the first time, and returns what
/// was said. A notice (`reply` false) is printed here; a reply's first line
/// is printed by its command, through [`first_line`], with its later ones.
pub(super) fn note(way: &str, why: &str, reply: bool) -> Said {
    let said = said(TIMES.fetch_add(1, Ordering::Relaxed), way, why);
    if let Said::First(line) = &said {
        if !reply {
            crate::commands::console_notice(&first_line(line, false));
            crate::notice::tell(line);
        }
        // Safety: the hook log's own writer, from the engine's thread.
        unsafe { crate::debug::report(&format!("studio_panel: {line}")) };
    }
    said
}

/// What the console key did with the game's console window.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ConsoleKey {
    /// Hidden, and the Console tab opened in its place.
    Tab(String),
    /// Never hidden: the window can't open on this install.
    KeptStock(String),
    /// Hidden, then shown again when the window failed to open.
    StockBack(String),
}

/// The console key's swap of the game's console window for the Console tab.
/// `lasting` is why the window can't open this session, if it can't;
/// `set_stock_visible` shows or hides the console window and `open_tab`
/// opens the Console tab. The stock console is hidden only to be replaced,
/// and comes back when the tab doesn't open: the key never leaves the player
/// without a console.
pub(super) fn console_key(
    lasting: Option<String>,
    mut set_stock_visible: impl FnMut(bool),
    open_tab: impl FnOnce() -> Result<String, String>,
) -> ConsoleKey {
    if let Some(why) = lasting {
        return ConsoleKey::KeptStock(why);
    }
    set_stock_visible(false);
    match open_tab() {
        Ok(state) => ConsoleKey::Tab(state),
        Err(why) => {
            set_stock_visible(true);
            ConsoleKey::StockBack(why)
        }
    }
}

/// Whether `why` differs from the reason last said, `last`, which it
/// replaces when it does.
fn new_reason(last: &mut Option<String>, why: &str) -> bool {
    if last.as_deref() == Some(why) {
        return false;
    }
    *last = Some(why.to_string());
    true
}

/// What [`note_back`] says when the Console tab failed for `why`.
fn back_line(why: &str) -> String {
    format!(
        "The console key could not open the Console tab, so the game's own console stays up -- {why}"
    )
}

/// Prints and logs why the Console tab failed after the console was hidden
/// ([`ConsoleKey::StockBack`]), unless it is the reason said last time.
pub(super) fn note_back(why: &str) {
    let fresh = LAST_BACK.with(|last| {
        last.try_borrow_mut()
            .is_ok_and(|mut last| new_reason(&mut last, why))
    });
    if !fresh {
        return;
    }
    let line = back_line(why);
    crate::notice::warn(&line);
    // Safety: the hook log's own writer, from the engine's thread.
    unsafe { crate::debug::report(&format!("studio_panel: {line}")) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_console_stays_up_when_the_window_cannot_open_on_this_install() {
        let mut calls = Vec::new();
        let mut tried = false;
        let done = console_key(
            Some("GameUI.dll is a build this was not checked against".into()),
            |on| calls.push(on),
            || {
                tried = true;
                Ok(String::new())
            },
        );
        assert!(matches!(done, ConsoleKey::KeptStock(_)));
        assert!(calls.is_empty(), "the stock console was touched: {calls:?}");
        assert!(
            !tried,
            "the window was tried on an install it can't open on"
        );
    }

    #[test]
    fn the_console_comes_back_when_the_tab_fails_to_open() {
        let mut calls = Vec::new();
        let done = console_key(None, |on| calls.push(on), || Err("no menu".into()));
        assert_eq!(done, ConsoleKey::StockBack("no menu".into()));
        assert_eq!(calls, vec![false, true]);
    }

    #[test]
    fn the_console_is_swapped_for_the_tab_when_the_window_opens() {
        let mut calls = Vec::new();
        let done = console_key(None, |on| calls.push(on), || Ok("open".into()));
        assert_eq!(done, ConsoleKey::Tab("open".into()));
        assert_eq!(calls, vec![false]);
    }

    #[test]
    fn a_tab_failure_is_said_again_only_when_its_reason_changes() {
        let mut last = None;
        assert!(new_reason(&mut last, "no menu"));
        assert!(!new_reason(&mut last, "no menu"));
        assert!(new_reason(&mut last, "no panel"));
        assert!(new_reason(&mut last, "no menu"));
    }

    #[test]
    fn a_typed_ds_ui_panel_gets_its_first_line_untagged() {
        let why = "GameUI.dll is a build this was not checked against";
        let first = |way| match said(0, way, why) {
            Said::First(line) => line,
            Said::Again(_) => panic!("the first time says nothing"),
        };
        let typed = first_line(&first("ds_ui_panel did nothing"), true);
        assert!(typed.starts_with("ds_ui_panel did nothing -- "), "{typed}");
        assert!(!typed.contains("[DoD Studio]"), "{typed}");
        assert!(typed.ends_with('\n'), "{typed:?}");
        for way in [
            "The console key opened the game's own console",
            "viewdemo kept the game's own VCR bar",
        ] {
            let own = first_line(&first(way), false);
            assert_eq!(own, format!("[DoD Studio] {}\n", first(way)));
        }
    }

    #[test]
    fn the_console_key_lines_open_with_a_capital() {
        let back = back_line("no menu");
        assert!(
            back.starts_with("The console key could not open the Console tab"),
            "{back}"
        );
    }

    #[test]
    fn the_reason_is_said_in_full_only_the_first_time() {
        let why = "GameUI.dll is a build this was not checked against (timestamp 0x1, size 0x2)";
        let Said::First(line) = said(0, "The console key opened the game's own console", why)
        else {
            panic!("the first time says nothing");
        };
        assert!(line.contains(why), "{line}");
        assert!(line.contains("The console key opened the game's own console"));
        assert_eq!(
            said(1, "viewdemo kept the game's own VCR bar", why),
            Said::Again(2)
        );
        assert_eq!(said(14, "the console key", why), Said::Again(15));
    }
}
