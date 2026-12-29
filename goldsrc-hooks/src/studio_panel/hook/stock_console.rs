//! The game's own console window, for a notice that has to be seen where it is
//! the console in use (#2354, `panel_toggles::show_console`).

use super::*;

/// What the engine's `toggleconsole` would find. An open console counts as
/// open also while the menu around it is closed, as it does to the engine.
pub(in super::super) fn stock_console() -> StockConsole {
    let Ok(vgui) = Vgui::get() else {
        return StockConsole::Closed;
    };
    // Safety: VGUI's own panel lookups, on the engine's thread.
    unsafe {
        match vgui.popup(CONSOLE) {
            Some(console) if vgui.visible(console) => StockConsole::Open,
            Some(console) if !vgui.shown(vgui.parent_of(console)) => StockConsole::NoMenu,
            _ => StockConsole::Closed,
        }
    }
}
