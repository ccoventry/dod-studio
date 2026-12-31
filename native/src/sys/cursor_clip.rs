//! Releases the mouse after Studio ends the game (#1095).
//!
//! A game in front confines the pointer to its window with `ClipCursor`, a
//! desktop-wide setting. A game that is killed never releases it, and Windows
//! only resets it on the next foreground change, so after a batch taskkills
//! `hl.exe` the pointer stays boxed in until the user Alt+Tabs.
//!
//! Windows doesn't say which program confined the pointer, so another game's
//! confinement is told by its window ([`held_by_another`]), looked at while the
//! game about to be ended still has one of its own.

/// A part of the desktop, in screen pixels, laid out as Windows' `RECT`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    fn holds(&self, inner: &Area) -> bool {
        self.left <= inner.left
            && self.top <= inner.top
            && self.right >= inner.right
            && self.bottom >= inner.bottom
    }
}

/// Where another program than game `pid` confines the pointer right now,
/// `None` when nothing does, the game does, or it can't be told: limits as
/// wide as the whole desktop look like none. Ask it before ending the game,
/// whose windows it goes by, and give the answer to [`release`].
#[cfg(windows)]
pub fn held_by_another(pid: u32) -> Option<Area> {
    let confined = win::confined()?;
    let (front, owner) = win::front_window()?;
    let front = (owner != pid).then_some(front);
    is_anothers(&confined, &win::windows_of(pid), front.as_ref()).then_some(confined)
}

#[cfg(not(windows))]
pub fn held_by_another(_pid: u32) -> Option<Area> {
    None
}

/// Whether the pointer's limits `confined` are another program's than the
/// game's with windows `game`: they lie in the `front` window, which is not
/// the game's (`None` when it is), and in no window of the game's. Windows
/// lifts a confinement when another window comes to the front, so the one in
/// front has set it. A game with no window says nothing, and is taken for the
/// one that did: a pointer left boxed in is worse than one let out.
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "Windows only, tested everywhere")
)]
fn is_anothers(confined: &Area, game: &[Area], front: Option<&Area>) -> bool {
    !game.is_empty()
        && !game.iter().any(|window| window.holds(confined))
        && front.is_some_and(|window| window.holds(confined))
}

/// Lifts the pointer confinement, if there is one, unless it is the one
/// `others` names ([`held_by_another`]). Call it only once the game has left
/// the process list, so it never takes the mouse from a running game. Returns
/// whether a confinement was lifted.
#[cfg(windows)]
pub fn release(others: Option<Area>) -> bool {
    let confined = win::confined();
    if confined.is_none() || confined == others {
        return false;
    }
    win::unclip();
    true
}

#[cfg(not(windows))]
pub fn release(_others: Option<Area>) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(left: i32, top: i32, right: i32, bottom: i32) -> Area {
        Area {
            left,
            top,
            right,
            bottom,
        }
    }

    const SCREEN: Area = Area {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    #[test]
    fn a_confinement_in_the_ended_games_own_window_is_its_own() {
        let window = area(100, 100, 1396, 859);
        let inside = area(108, 131, 1388, 851);
        assert!(!is_anothers(&inside, &[window], None), "in front");
        // Behind another program's full screen window.
        assert!(!is_anothers(&inside, &[window], Some(&SCREEN)));
    }

    #[test]
    fn a_confinement_in_another_programs_front_window_is_not_the_games() {
        let game = area(100, 100, 1396, 859);
        assert!(is_anothers(&SCREEN, &[game], Some(&SCREEN)));
        // The game is minimized: Windows parks its window out of sight.
        let parked = area(-32000, -32000, -31840, -31972);
        let other = area(200, 200, 1000, 800);
        assert!(is_anothers(&other, &[parked], Some(&other)));
    }

    #[test]
    fn a_confinement_nothing_accounts_for_is_taken_for_the_games() {
        let game = area(100, 100, 1396, 859);
        let elsewhere = area(1500, 0, 1900, 400);
        // Outside the window in front, or the game is the one in front.
        assert!(!is_anothers(&elsewhere, &[game], Some(&game)));
        assert!(!is_anothers(&elsewhere, &[game], None));
        // The game has no window to go by.
        assert!(!is_anothers(&SCREEN, &[], Some(&SCREEN)));
    }
}

#[cfg(windows)]
mod win {
    use super::Area;
    use crate::sys::window_list::{self, Hwnd};

    const SM_XVIRTUALSCREEN: i32 = 76;
    const SM_YVIRTUALSCREEN: i32 = 77;
    const SM_CXVIRTUALSCREEN: i32 = 78;
    const SM_CYVIRTUALSCREEN: i32 = 79;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn ClipCursor(rect: *const Area) -> i32;
        fn GetClipCursor(rect: *mut Area) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
        fn GetForegroundWindow() -> Hwnd;
        fn GetWindowRect(window: Hwnd, rect: *mut Area) -> i32;
    }

    /// The whole desktop: what `GetClipCursor` reports with no confinement.
    fn desktop() -> Area {
        unsafe {
            let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
            Area {
                left,
                top,
                right: left + GetSystemMetrics(SM_CXVIRTUALSCREEN),
                bottom: top + GetSystemMetrics(SM_CYVIRTUALSCREEN),
            }
        }
    }

    fn current() -> Option<Area> {
        let mut rect = Area::default();
        (unsafe { GetClipCursor(&mut rect) } != 0).then_some(rect)
    }

    /// The pointer's limits, when something confines it.
    pub fn confined() -> Option<Area> {
        current().filter(|rect| *rect != desktop())
    }

    fn area_of(window: Hwnd) -> Option<Area> {
        let mut rect = Area::default();
        // SAFETY: `rect` is a valid out pointer; a closed window only fails.
        (unsafe { GetWindowRect(window, &mut rect) } != 0).then_some(rect)
    }

    /// The window in front and the pid of its program, `None` when none is.
    pub fn front_window() -> Option<(Area, u32)> {
        // SAFETY: no arguments; returns 0 when no window is in front.
        let window = unsafe { GetForegroundWindow() };
        Some((area_of(window)?, window_list::owner(window)))
    }

    /// Every visible window of process `pid`.
    pub fn windows_of(pid: u32) -> Vec<Area> {
        window_list::top_level_windows()
            .into_iter()
            .filter(|&window| window_list::owner(window) == pid && window_list::is_visible(window))
            .filter_map(area_of)
            .collect()
    }

    pub fn unclip() {
        unsafe {
            ClipCursor(std::ptr::null());
        }
    }

    #[cfg(test)]
    pub fn clip(rect: &Area) {
        unsafe {
            ClipCursor(rect);
        }
    }

    /// Moves the real pointer's limits, so it only runs by hand:
    /// `cargo test -p native cursor_clip -- --ignored`.
    #[test]
    #[ignore = "moves the real pointer's limits"]
    fn a_confinement_left_behind_is_lifted() {
        unclip();
        assert_eq!(confined(), None, "nothing confined to start with");
        assert!(!super::release(None));
        let corner = Area {
            left: 0,
            top: 0,
            right: 200,
            bottom: 200,
        };
        clip(&corner);
        assert_eq!(confined(), Some(corner));
        assert!(!super::release(Some(corner)), "another program's stays");
        assert_eq!(confined(), Some(corner));
        assert!(super::release(None));
        assert_eq!(current(), Some(desktop()));
    }
}
