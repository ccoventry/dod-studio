//! Gives the game window its capture size back while a batch is watched in
//! front (`ds_capture_stay_behind 2`, [`crate::hlae_window`]).
//!
//! HLAE reads a picture of the size the game started with, whatever the window
//! has, so a window the user drags, snaps or maximises gives clips with black
//! rows or a cut picture (#1337 measured one 19 rows short). HLAE's own popup
//! set the size at every clip; without it nothing else does.

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::hlae_window::{Rect, command_line, window_rect};

/// The client size [`keep`] ended up with when Windows didn't give it the
/// right one, so it doesn't try again until that changes. 0 for none.
static SIZE_REFUSED: AtomicU64 = AtomicU64::new(0);

const SW_SHOWNOACTIVATE: i32 = 4;
const SWP_NOMOVE: u32 = 0x2;
const SWP_NOZORDER: u32 = 0x4;
const SWP_NOACTIVATE: u32 = 0x10;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetClientRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
    fn IsZoomed(hwnd: *mut c_void) -> i32;
    fn ShowWindow(hwnd: *mut c_void, cmd: i32) -> i32;
    fn SetWindowPos(
        hwnd: *mut c_void,
        after: isize,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        flags: u32,
    ) -> i32;
}

fn report(line: &str) {
    unsafe { crate::debug::report(&format!("capture_window_size: {line}")) };
}

/// The picture size the game was started with (`-w` and `-h`), which HLAE
/// captures. `None` without both.
fn started_size<S: AsRef<str>>(args: &[S]) -> Option<(i32, i32)> {
    let after = |flag: &str| {
        let at = args
            .iter()
            .position(|a| a.as_ref().eq_ignore_ascii_case(flag))?;
        let size: i32 = args.get(at + 1)?.as_ref().parse().ok()?;
        (size > 0).then_some(size)
    };
    Some((after("-w")?, after("-h")?))
}

/// The outer size that gives a window of `outer` with a client area of
/// `client` one of `wanted`; `None` when it has it.
fn outer_for(wanted: (i32, i32), client: (i32, i32), outer: (i32, i32)) -> Option<(i32, i32)> {
    (client != wanted).then(|| {
        let grown = |outer: i32, client: i32, wanted: i32| {
            outer.saturating_sub(client).saturating_add(wanted)
        };
        (
            grown(outer.0, client.0, wanted.0),
            grown(outer.1, client.1, wanted.1),
        )
    })
}

pub fn client_size(hwnd: *mut c_void) -> Option<(i32, i32)> {
    let mut r = Rect::default();
    (unsafe { GetClientRect(hwnd, &mut r) } != 0).then_some((r.right - r.left, r.bottom - r.top))
}

/// Gives a window the user resized the size the game was started with. On the
/// game's thread.
pub fn keep(hwnd: *mut c_void) {
    static STARTED: OnceLock<Option<(i32, i32)>> = OnceLock::new();
    let started = STARTED.get_or_init(|| started_size(&command_line()));
    let (Some(wanted), Some(client)) = (*started, client_size(hwnd)) else {
        return;
    };
    let packed = |(width, height): (i32, i32)| (width as u32 as u64) << 32 | height as u32 as u64;
    if client == wanted || SIZE_REFUSED.load(Ordering::Relaxed) == packed(client) {
        return;
    }
    if unsafe { IsZoomed(hwnd) } != 0 {
        unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    }
    let outer = window_rect(hwnd).map(|r| (r.right - r.left, r.bottom - r.top));
    let size = client_size(hwnd)
        .zip(outer)
        .and_then(|(client, outer)| outer_for(wanted, client, outer));
    if let Some((width, height)) = size {
        unsafe {
            SetWindowPos(
                hwnd,
                0,
                0,
                0,
                width,
                height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    let now = client_size(hwnd).unwrap_or_default();
    SIZE_REFUSED.store(
        if now == wanted { 0 } else { packed(now) },
        Ordering::Relaxed,
    );
    report(&format!(
        "the game's picture was {}x{}, not the {}x{} it captures; it is {}x{} now",
        client.0, client.1, wanted.0, wanted.1, now.0, now.1
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resized_window_gets_the_size_the_game_started_with() {
        let args = ["hl.exe", "-game", "dod", "-w", "1280", "-H", "720"];
        assert_eq!(started_size(&args), Some((1280, 720)));
        assert_eq!(started_size(&["hl.exe", "-w", "1280"]), None);
        assert_eq!(started_size(&["hl.exe", "-w", "-h", "720"]), None);
        let wanted = (1280, 720);
        assert_eq!(outer_for(wanted, wanted, (1296, 759)), None);
        // Dragged smaller, and snapped to a taller half of the screen.
        assert_eq!(
            outer_for(wanted, (1000, 500), (1016, 539)),
            Some((1296, 759))
        );
        assert_eq!(
            outer_for(wanted, (944, 1001), (960, 1040)),
            Some((1296, 759))
        );
    }
}
