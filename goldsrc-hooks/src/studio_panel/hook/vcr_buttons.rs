//! The VCR bar's own Start, Play, Pause and other buttons on the playback
//! strip (#899), lent like its time slider ([`LOANS`]), so they look as they
//! do on the bar, whatever its layout draws on them. Each one's slot is a
//! button of ours with the same command, which shows while there is no bar to
//! lend its own, or the bar's layout has none to show.

use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

/// Whether the bar has lent a button this session. A panel hears every button
/// that was ever put on it, so from then on the playback strip gets a copy of
/// each press of the bar's own buttons, back on the bar included.
static EVER_LENT: AtomicBool = AtomicBool::new(false);

/// Shows our own button in each slot the bar's isn't in. Runs every frame
/// while the window shows, after the loans.
pub(super) unsafe fn update(vgui: &Vgui, lent: &Lent) {
    unsafe {
        let page = vpanel_of(PAGE_OBJECTS[PLAYBACK_PAGE].load(Ordering::Acquire) as *mut c_void);
        if page == 0 {
            return;
        }
        for loan in LOANS.iter().filter(|l| is_vcr_button(l)) {
            let on_loan = lent
                .borrowed
                .iter()
                .any(|b| vgui.name_is(b.control, loan.control) && vgui.visible(b.control));
            if on_loan && !EVER_LENT.swap(true, Ordering::AcqRel) {
                crate::debug::report(
                    "studio_panel: the VCR bar lends the playback strip its buttons",
                );
            }
            if let Some(ours) = vgui.child_named(page, loan.slot)
                && vgui.visible(ours) == on_loan
            {
                vgui.set_visible(ours, !on_loan);
            }
        }
    }
}

/// Whether `command`, heard by the playback strip, is the copy of a press the
/// bar has already acted on: ours say `vcr play`, the bar's `play`.
pub(super) fn is_echo(command: &str) -> bool {
    EVER_LENT.load(Ordering::Acquire) && is_lent_command(command)
}
