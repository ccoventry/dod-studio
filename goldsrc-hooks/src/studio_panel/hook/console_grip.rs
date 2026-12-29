//! The grip between the tabs and the console (#899): dragged up or down, it
//! gives the console's history more or less of the window's height. The place
//! it is left at comes back with the window's own (`ds_ui_remember_layout`).

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use super::*;

/// The console history's part of the height to share, in thousandths.
static SHARE: AtomicI32 = AtomicI32::new(regions::DEFAULT_SHARE);
/// Whether the mouse's button was down last frame, so a drag starts only with
/// a press on the grip.
static WAS_DOWN: AtomicBool = AtomicBool::new(false);
/// What the share is remembered under.
const REMEMBERED: &str = "DodStudio/ConsoleShare";

thread_local! {
    /// Where the mouse and the history's height were when the drag began.
    static DRAG: std::cell::Cell<Option<(i32, i32)>> = const { std::cell::Cell::new(None) };
}

pub(super) fn share() -> i32 {
    SHARE.load(Ordering::Acquire)
}

/// Takes the share remembered, for a window just built.
pub(super) fn restore() {
    if let Some(share) = crate::window_layout::remembered_number(REMEMBERED) {
        SHARE.store(share.clamp(0, 1000), Ordering::Release);
    }
}

/// Follows the mouse. Runs every frame while the window shows, before the
/// parts are placed; `now` is where they are.
pub(super) unsafe fn update(vgui: &Vgui, frame_vp: Vpanel, now: &regions::Regions) {
    let down = mouse_down();
    let pressed = down && !WAS_DOWN.swap(down, Ordering::AcqRel);
    if !down {
        WAS_DOWN.store(false, Ordering::Release);
        if DRAG.take().is_some() {
            crate::window_layout::remember_number(REMEMBERED, share());
            // Safety: the hook log's own writer, from the engine's thread.
            unsafe {
                crate::debug::report(&format!(
                    "studio_panel: the console's history is {} px tall now",
                    now.history
                ))
            };
        }
        return;
    }
    let Some((_, y)) = cursor() else { return };
    if pressed {
        let on_grip = unsafe {
            vgui.shown(frame_vp)
                && vgui
                    .child_named(frame_vp, CONSOLE_GRIP)
                    .is_some_and(|vp| under_mouse(vgui, vp))
        };
        DRAG.set(on_grip.then_some((y, now.history)));
    }
    if let Some((from, history)) = DRAG.get() {
        SHARE.store(
            regions::share_of(history + from - y, now.spare),
            Ordering::Release,
        );
    }
}
