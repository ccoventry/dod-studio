//! The ways into the window: `viewdemo` (`ds_ui_viewdemo_in_panel`), the
//! console key (`ds_ui_console_in_panel`), DoD Studio's main menu, and a
//! console notice the player has to see ([`show_console`]).

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::setting::Setting;

/// How many frames after `viewdemo` to wait for the VCR bar to appear.
const VIEWDEMO_WAIT_FRAMES: u32 = 600;

/// `ds_ui_viewdemo_in_panel 1`: `viewdemo` opens our window, whose playback
/// controls stand in for the VCR bar, and parks the bar off screen. Not `ds_ui_panel_...`:
/// no name may be the start of another (the console's autocomplete).
pub const VIEWDEMO_NAME: &str = console_name!("ui_viewdemo_in_panel");
/// The cvar, or its default (on) when it could not be registered.
pub static VIEWDEMO_IN_PANEL: Setting = Setting::new(VIEWDEMO_NAME, true);
/// Frames left to wait for the VCR bar after a `viewdemo`, or 0.
pub(super) static VIEWDEMO_PENDING: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// `ds_ui_console_in_panel 1`: the console key (`toggleconsole`) opens our
/// window, with its console, instead of the console window.
pub const CONSOLE_NAME: &str = console_name!("ui_console_in_panel");
/// The cvar, or its default (on) when it could not be registered.
pub static CONSOLE_IN_PANEL: Setting = Setting::new(CONSOLE_NAME, true);
/// Frames left to wait for the console window after `toggleconsole`, or 0.
pub(super) static CONSOLE_PENDING: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);
/// The engine's own `toggleconsole`, once wrapped.
pub(super) static REAL_TOGGLECONSOLE: AtomicUsize = AtomicUsize::new(0);
static TOGGLECONSOLE_WRAPPED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(super) fn console_in_panel() -> bool {
    CONSOLE_IN_PANEL.on()
}

/// Wraps `toggleconsole` (the console key's binding), once the engine has it.
pub(super) fn wrap_toggleconsole() {
    if TOGGLECONSOLE_WRAPPED.load(Ordering::Relaxed) {
        return;
    }
    let mut found = false;
    crate::cmd_list::for_each(|name, entry| {
        if name.eq_ignore_ascii_case(b"toggleconsole") {
            found |= crate::cmd_list::wrap(entry, &REAL_TOGGLECONSOLE, wrapped_toggleconsole);
        }
    });
    if found {
        TOGGLECONSOLE_WRAPPED.store(true, Ordering::Relaxed);
        unsafe {
            crate::debug::report("studio_panel: wrapped toggleconsole for ds_ui_console_in_panel")
        };
    }
}

/// The engine's own `toggleconsole` handler (`Con_ToggleConsole_f`), whether
/// or not [`wrap_toggleconsole`] has swapped it for ours yet. None until the
/// engine's command list is reachable.
pub fn engine_toggleconsole() -> Option<usize> {
    let mut handler = None;
    crate::cmd_list::for_each(|name, entry| {
        if name.eq_ignore_ascii_case(b"toggleconsole") {
            handler = entry.function.map(|f| {
                let ours: crate::engine::ConsoleCommandFn = wrapped_toggleconsole;
                if f as usize == ours as usize {
                    REAL_TOGGLECONSOLE.load(Ordering::Relaxed)
                } else {
                    f as usize
                }
            });
        }
    });
    handler.filter(|&address| address != 0)
}

/// The console key. With `ds_ui_console_in_panel 1` it goes back to the
/// game when our window is on screen, leaving it open for the next ESC, or to
/// the input line at the main menu, where there is no game to go back to;
/// otherwise it runs the engine's own `toggleconsole` (which also brings up
/// the menu when in game) and [`poll`] then swaps the console window for ours.
unsafe extern "C" fn wrapped_toggleconsole() {
    if console_in_panel() {
        #[cfg(target_arch = "x86")]
        match hook::console_key() {
            // The game closes its console window its own way, which also
            // closes the menu. That also keeps ESC on the main menu from
            // bringing the stock console back.
            hook::KeyDone::BackToGame => {
                unsafe {
                    crate::debug::report("studio_panel: the console key went back to the game");
                    crate::cmd_list::call_real(&REAL_TOGGLECONSOLE);
                }
                return;
            }
            hook::KeyDone::ToInputLine => return,
            hook::KeyDone::Nothing => {}
        }
        CONSOLE_PENDING.store(VIEWDEMO_WAIT_FRAMES, Ordering::Release);
    }
    unsafe { crate::cmd_list::call_real(&REAL_TOGGLECONSOLE) };
}

/// Brings the console up, so a player who isn't looking at it sees a notice
/// just printed there: our window's, or the game's own console where that
/// is the one in use. While the menu is closed nothing shows until the next
/// ESC, so nothing covers a game that plays or records.
pub(crate) fn show_console() {
    #[cfg(target_arch = "x86")]
    {
        let shown = bring_up_console(
            console_in_panel(),
            hook::lasting_reason(),
            || hook::open_on(CONSOLE_PAGE, false),
            hook::stock_console,
            || {
                // Safety: the engine's own handler, on the engine's thread.
                unsafe { crate::cmd_list::call_real(&REAL_TOGGLECONSOLE) };
                REAL_TOGGLECONSOLE.load(Ordering::Relaxed) != 0
            },
        );
        unsafe { crate::debug::report(&format!("studio_panel: a console notice -- {shown}")) };
    }
}

/// The game's own console window, as [`bring_up_console`] finds it.
#[derive(Clone, Copy)]
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only the 32-bit window looks for it")
)]
pub(super) enum StockConsole {
    Open,
    Closed,
    /// Closed, and so is the menu it opens in.
    NoMenu,
}

/// Shows our window's console when it is the one in use (`in_panel`) and the
/// window can open. Otherwise the game's own console, if `toggle_stock`, which
/// says whether it ran, would open it: it closes an open one, and with the
/// menu closed it brings that up over the game. Returns what it did, for the
/// log.
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only the 32-bit window calls it")
)]
fn bring_up_console(
    in_panel: bool,
    lasting: Option<String>,
    open_tab: impl FnOnce() -> Result<String, String>,
    stock: impl FnOnce() -> StockConsole,
    toggle_stock: impl FnOnce() -> bool,
) -> String {
    let why = match (in_panel, lasting) {
        (false, _) => format!("{CONSOLE_NAME} is 0"),
        (true, Some(why)) => why,
        (true, None) => match open_tab() {
            Ok(state) => return format!("in the DoD Studio window ({state})"),
            Err(why) => why,
        },
    };
    match stock() {
        StockConsole::Open => format!("in the game's own console, already open ({why})"),
        StockConsole::NoMenu => format!("only a console line, the menu is closed ({why})"),
        StockConsole::Closed if toggle_stock() => format!("in the game's own console ({why})"),
        StockConsole::Closed => {
            format!("only a console line, no toggleconsole to open it with ({why})")
        }
    }
}

pub(crate) fn viewdemo_in_panel() -> bool {
    VIEWDEMO_IN_PANEL.on()
}

/// Called by `demo_reload`'s `viewdemo` wrapper for a bare `viewdemo`, which
/// on its own only prints its usage. With `ds_ui_viewdemo_in_panel 1` it
/// opens our window instead, as `viewdemo` opens the VCR bar, and returns
/// whether it did.
pub fn bare_viewdemo() -> bool {
    if !viewdemo_in_panel() {
        return false;
    }
    #[cfg(target_arch = "x86")]
    {
        // The engine's own viewdemo already brought the bar back.
        if let Some(why) = hook::lasting_reason() {
            unavailable::note("viewdemo kept the game's own VCR bar", &why, false);
            return true;
        }
        match hook::open_on(PLAYBACK_PAGE, false) {
            Ok(state) => {
                crate::commands::console_notice(&format!("viewdemo opened the window -- {state}\n"))
            }
            Err(why) => {
                crate::notice::warn(&format!("viewdemo could not open the window -- {why}"))
            }
        }
        true
    }
    #[cfg(not(target_arch = "x86"))]
    false
}

/// The main menu DoD Studio writes, in `dod_addon` (read only with
/// `-addons`, #412, and over the game's own `dod\resource` one, which is the
/// user's and never written). "DoD Studio" opens our window; in a game or a
/// demo the menu also has Resume and Disconnect; Options and Quit stay.
const GAME_MENU: &str = include_str!("../../ui/GameMenu.res");
/// What marks a `dod_addon` menu as DoD Studio's own, to be kept up to date;
/// any other file there is left alone.
const GAME_MENU_MARK: &str = "DoD Studio";

/// What to do with `dod_addon\resource\GameMenu.res`, given what is there.
fn game_menu_action(existing: Option<&str>) -> Option<&'static str> {
    match existing {
        None => Some("wrote"),
        Some(text) if text == GAME_MENU => None,
        Some(text) if text.contains(GAME_MENU_MARK) => Some("updated"),
        Some(_) => None,
    }
}

/// Writes DoD Studio's main menu into `dod_addon`, unless a menu that isn't
/// ours is already there. Runs at load, before GameUI reads the menu.
/// `GOLDSRC_HOOKS_GAME_MENU=0` turns it off.
pub fn write_game_menu() {
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
    else {
        return;
    };
    // `<game folder>_addon`, which `-addons` puts on the engine's search
    // path for whatever `-game` names (#402).
    let path = dir
        .join(crate::game_folder::addon_name())
        .join("resource")
        .join("GameMenu.res");
    let existing = std::fs::read_to_string(&path).ok();
    let Some(verb) = game_menu_action(existing.as_deref()) else {
        if existing.is_some_and(|t| !t.contains(GAME_MENU_MARK)) {
            unsafe {
                crate::debug::report(&format!(
                    "studio_panel: {} is not DoD Studio's, left alone",
                    path.display()
                ))
            };
        }
        return;
    };
    let written = path
        .parent()
        .is_some_and(|p| std::fs::create_dir_all(p).is_ok())
        && std::fs::write(&path, GAME_MENU).is_ok();
    unsafe {
        crate::debug::report(&format!(
            "studio_panel: {} the DoD Studio main menu at {}{}",
            if written { verb } else { "could not write" },
            path.display(),
            if written {
                " (shown when the game is launched with -addons)"
            } else {
                ""
            }
        ))
    };
}

/// Called by `demo_reload`'s `viewdemo` wrapper after the engine's own
/// `viewdemo` ran: the bar appears a few frames later, and [`poll`] opens our
/// window then.
pub fn after_viewdemo() {
    if viewdemo_in_panel() {
        VIEWDEMO_PENDING.store(VIEWDEMO_WAIT_FRAMES, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A notice nobody sees leaves Options > Video doing nothing for no
    /// reason given (#2354).
    #[test]
    fn a_notice_comes_up_in_the_console_that_is_in_use() {
        let run = |in_panel, lasting: Option<&str>, opens: bool, stock| {
            let (mut opened, mut toggled) = (false, false);
            bring_up_console(
                in_panel,
                lasting.map(str::to_string),
                || {
                    opened = opens;
                    if opens {
                        Ok(String::new())
                    } else {
                        Err("no".into())
                    }
                },
                || stock,
                || {
                    toggled = true;
                    true
                },
            );
            (opened, toggled)
        };
        const TAB: (bool, bool) = (true, false);
        const STOCK: (bool, bool) = (false, true);
        const LEFT_ALONE: (bool, bool) = (false, false);
        use StockConsole::{Closed, NoMenu, Open};
        assert_eq!(run(true, None, true, Closed), TAB);
        assert_eq!(run(false, None, true, Closed), STOCK, "the setting is off");
        assert_eq!(run(true, Some("unknown"), true, Closed), STOCK);
        assert_eq!(run(true, None, false, Closed), STOCK, "failed to open");
        for (in_panel, lasting, opens) in [
            (false, None, true),
            (true, Some("unknown"), true),
            (true, None, false),
        ] {
            for stock in [Open, NoMenu] {
                assert_eq!(run(in_panel, lasting, opens, stock), LEFT_ALONE);
            }
        }
    }

    #[test]
    fn a_console_that_never_opened_is_not_logged_as_shown() {
        let closed = || StockConsole::Closed;
        let unused = || Ok(String::new());
        let line = |ran| bring_up_console(false, None, unused, closed, || ran);
        assert!(line(true).starts_with("in the game's own console"));
        assert!(line(false).starts_with("only a console line"));
    }

    #[test]
    fn the_main_menu_is_written_only_over_our_own() {
        assert_eq!(game_menu_action(None), Some("wrote"));
        assert_eq!(game_menu_action(Some(GAME_MENU)), None);
        assert_eq!(
            game_menu_action(Some("// DoD Studio old menu")),
            Some("updated")
        );
        assert_eq!(game_menu_action(Some("\"GameMenu\" { }")), None);
        assert!(GAME_MENU.contains(GAME_MENU_MARK));
        assert!(GAME_MENU.contains("engine ds_ui_panel 1"));
    }
}
