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

/// Whether `command`, just heard by the playback strip, is the copy of a press
/// the bar acts on itself ([`is_copy`]).
pub(super) unsafe fn is_echo(command: &str) -> bool {
    let ever_lent = EVER_LENT.load(Ordering::Acquire);
    ever_lent && is_copy(command, ever_lent, unsafe { pressed() })
}

/// Whose control the mouse is on, in the window that is in front there: a
/// button sends its command as the mouse lets go of it.
unsafe fn pressed() -> Pressed {
    let Ok(vgui) = Vgui::get() else {
        return Pressed::Unknown;
    };
    unsafe {
        let Some((_, frame_vp)) = window(&vgui) else {
            return Pressed::Unknown;
        };
        let front = front_under_mouse(&vgui, frame_vp);
        if front.is_some() && front == vgui.bar() {
            return Pressed::Bars;
        }
        if front != Some(frame_vp) {
            return Pressed::Unknown;
        }
        let page = vpanel_of(PAGE_OBJECTS[PLAYBACK_PAGE].load(Ordering::Acquire) as *mut c_void);
        let under: Vec<Vpanel> = vgui
            .child_list(page)
            .into_iter()
            .filter(|&c| vgui.visible(c) && under_mouse(&vgui, c))
            .collect();
        let lent = LENT.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|lent| lent.borrowed.iter().any(|b| under.contains(&b.control)))
        });
        match (lent, under.is_empty()) {
            (true, _) => Pressed::Bars,
            (false, false) => Pressed::Ours,
            (false, true) => Pressed::Unknown,
        }
    }
}
