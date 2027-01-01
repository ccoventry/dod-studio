//! While a capture batch keeps the game behind (#434), the game's own calls
//! that would bring its window forward or move the user's pointer are turned
//! into ones that don't.
//!
//! Measured on 2026-10-11 with a foreground logger: PRE moved the pointer to
//! the centre of its window as the window opened and again as the first demo
//! loaded, and once confined it (the pointer stopped at x = 1080 while being
//! put back); the window opened on top of the user's for half a second, until
//! the game's busy start-up thread got round to a request to move it down.
//! Which modules call what, from their import tables (both movie installs):
//!
//! | | `SetCursorPos` | `ClipCursor` | `ShowWindow` | `SetWindowPos` |
//! |---|---|---|---|---|
//! | `hw.dll` (PRE only) | yes | | yes | |
//! | `SDL2.dll` | yes | yes | yes | yes |
//! | `vgui2.dll` | yes | | yes | yes |
//! | `vgui.dll` | | yes | yes | yes |
//!
//! POST's `hw.dll` imports none of them, which is why only PRE moved the
//! pointer on its own.
//!
//! A game started on a desktop of its own (`other_desktop`) gets the same
//! treatment for its calls on the pointer, whatever the setting says and
//! whichever window it takes for the front one. It never confines the pointer
//! at all, so there is never a confinement of its own left to lift, also when
//! the user looks at its desktop and leaves again. There `client.dll` is hooked
//! too: it sets Windows' own mouse acceleration
//! (`SystemParametersInfo(SPI_SETMOUSE)`, a call held back in every hidden run
//! on both builds, #2517) and, going by Valve's public `inputw32.cpp`, only
//! puts it back when the game lets go of the mouse.
//! On the ordinary desktop `client.dll` is left alone.
//!
//! Each module's import slot is pointed at a function here
//! that, while the game is meant to stay behind and isn't in the foreground,
//! swallows a pointer move or confinement and shows or moves the game window
//! without activating it, at the bottom of the stack. Otherwise it calls what
//! the slot held. Only these modules' own calls change (the same trade-off
//! `engine::loader::hook_import` makes); HLAE's are left alone.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleA;

use crate::pe;

/// The modules hooked, in the order of the `M` index below.
const MODULES: [&str; 5] = ["hw.dll", "SDL2.dll", "vgui2.dll", "vgui.dll", "client.dll"];
const N: usize = MODULES.len();
/// `client.dll`'s index: hooked only for a game on another desktop.
const CLIENT: usize = 4;

static HOOKED: [AtomicBool; N] = [const { AtomicBool::new(false) }; N];
static REAL_SET_CURSOR_POS: [AtomicPtr<c_void>; N] =
    [const { AtomicPtr::new(std::ptr::null_mut()) }; N];
static REAL_CLIP_CURSOR: [AtomicPtr<c_void>; N] =
    [const { AtomicPtr::new(std::ptr::null_mut()) }; N];
static REAL_SHOW_WINDOW: [AtomicPtr<c_void>; N] =
    [const { AtomicPtr::new(std::ptr::null_mut()) }; N];
static REAL_SET_WINDOW_POS: [AtomicPtr<c_void>; N] =
    [const { AtomicPtr::new(std::ptr::null_mut()) }; N];
static REAL_SYSTEM_PARAMETERS_INFO: [AtomicPtr<c_void>; N] =
    [const { AtomicPtr::new(std::ptr::null_mut()) }; N];

/// Set while the start-up watch runs, before the setting arrives over the pipe.
pub static STARTING_BEHIND: AtomicBool = AtomicBool::new(false);

static SWALLOWED_MOVES: AtomicU32 = AtomicU32::new(0);
static SWALLOWED_CLIPS: AtomicU32 = AtomicU32::new(0);
static SWALLOWED_SETTINGS: AtomicU32 = AtomicU32::new(0);

type SetCursorPosFn = unsafe extern "system" fn(i32, i32) -> i32;
type ClipCursorFn = unsafe extern "system" fn(*const c_void) -> i32;
type ShowWindowFn = unsafe extern "system" fn(*mut c_void, i32) -> i32;
type SystemParametersInfoFn = unsafe extern "system" fn(u32, u32, *mut c_void, u32) -> i32;
type SetWindowPosFn = unsafe extern "system" fn(*mut c_void, isize, i32, i32, i32, i32, u32) -> i32;

const SW_SHOWNORMAL: i32 = 1;
const SW_SHOWNOACTIVATE: i32 = 4;
const SW_SHOW: i32 = 5;
const SW_SHOWNA: i32 = 8;
const SW_RESTORE: i32 = 9;
const SW_SHOWDEFAULT: i32 = 10;
const HWND_TOP: isize = 0;
const HWND_BOTTOM: isize = 1;
const HWND_TOPMOST: isize = -1;
const SWP_NOSIZE: u32 = 0x1;
const SWP_NOMOVE: u32 = 0x2;
const SWP_NOZORDER: u32 = 0x4;
const SWP_NOACTIVATE: u32 = 0x10;
/// `SystemParametersInfo` actions that change the mouse for every program:
/// acceleration and speed.
const SPI_SETMOUSE: u32 = 0x4;
const SPI_SETMOUSESPEED: u32 = 0x71;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> *mut c_void;
    fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
    fn GetClassNameA(hwnd: *mut c_void, name: *mut u8, max: i32) -> i32;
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
    unsafe { crate::debug::report(&format!("behind_imports: {line}")) };
}

/// Whether the game is meant to be behind now: during the start-up watch, or
/// with `ds_capture_stay_behind` at 1.
fn wanted() -> bool {
    STARTING_BEHIND.load(Ordering::Acquire) || crate::hlae_window::wanted()
}

/// Whether one of the game's own windows (the game, its console) is in front.
pub(crate) fn game_in_front() -> bool {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_null() {
        return false;
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(fg, &mut pid) };
    pid == std::process::id()
}

fn holding_back() -> bool {
    wanted() && !game_in_front()
}

/// Why the game's calls on the pointer go no further.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hold {
    /// The game is meant to stay behind and isn't in front.
    Behind,
    /// The game was started on a desktop of its own.
    OtherDesktop,
}

impl Hold {
    /// For the log.
    fn why(self) -> &'static str {
        match self {
            Self::Behind => "the game is meant to stay behind",
            Self::OtherDesktop => "the game runs on a desktop of its own",
        }
    }
}

/// `other_desktop` is what holds a call back on a desktop of its own: a
/// confinement always, a move only while that desktop isn't in use.
fn pointer_hold(other_desktop: bool) -> Option<Hold> {
    if other_desktop {
        Some(Hold::OtherDesktop)
    } else {
        holding_back().then_some(Hold::Behind)
    }
}

/// Whether a `ClipCursor` call goes no further. `confines` is false for the
/// call that frees the pointer: a game on a desktop of its own never confined
/// it, so its call could only free it from what the user's own program did.
fn swallows_clip(hold: Option<Hold>, confines: bool) -> bool {
    match hold {
        None => false,
        Some(Hold::Behind) => confines,
        Some(Hold::OtherDesktop) => true,
    }
}

fn changes_the_mouse(action: u32) -> bool {
    matches!(action, SPI_SETMOUSE | SPI_SETMOUSESPEED)
}

fn is_game_window(hwnd: *mut c_void) -> bool {
    let mut class = [0u8; 32];
    let n = unsafe { GetClassNameA(hwnd, class.as_mut_ptr(), class.len() as i32) };
    class.get(..n.max(0) as usize) == Some(b"SDL_app".as_slice())
}

/// What a show command becomes for a window that must not come forward.
fn without_activation(cmd: i32) -> Option<i32> {
    match cmd {
        SW_SHOW => Some(SW_SHOWNA),
        SW_SHOWNORMAL | SW_RESTORE | SW_SHOWDEFAULT => Some(SW_SHOWNOACTIVATE),
        // Everything else: hiding and minimising are fine, and a window can't
        // be maximised (SW_SHOWMAXIMIZED) without activating it; the batch's
        // window isn't maximised.
        _ => None,
    }
}

/// `after` and `flags` for a z-order change that must not bring the window
/// forward.
fn kept_down(after: isize, flags: u32) -> (isize, u32) {
    let flags = flags | SWP_NOACTIVATE;
    if flags & SWP_NOZORDER == 0 && (after == HWND_TOP || after == HWND_TOPMOST) {
        (HWND_BOTTOM, flags)
    } else {
        (after, flags)
    }
}

fn real<F: Copy>(slot: &AtomicPtr<c_void>) -> F {
    let p = slot.load(Ordering::Acquire);
    // Safety: only ever stored from the IAT slot this replaces, which holds a
    // function of type `F`.
    unsafe { std::mem::transmute_copy::<*mut c_void, F>(&p) }
}

unsafe extern "system" fn set_cursor_pos<const M: usize>(x: i32, y: i32) -> i32 {
    if let Some(hold) = pointer_hold(crate::other_desktop::elsewhere()) {
        if SWALLOWED_MOVES.fetch_add(1, Ordering::Relaxed) < 5 {
            report(&format!(
                "{} moved the pointer to ({x}, {y}); left it where the user has it ({})",
                MODULES[M],
                hold.why()
            ));
        }
        return 1;
    }
    unsafe { real::<SetCursorPosFn>(&REAL_SET_CURSOR_POS[M])(x, y) }
}

unsafe extern "system" fn clip_cursor<const M: usize>(rect: *const c_void) -> i32 {
    let confines = !rect.is_null();
    let hold = pointer_hold(crate::other_desktop::is_other());
    if swallows_clip(hold, confines) {
        if confines
            && let Some(hold) = hold
            && SWALLOWED_CLIPS.fetch_add(1, Ordering::Relaxed) < 5
        {
            report(&format!(
                "{} confined the pointer; left it free ({})",
                MODULES[M],
                hold.why()
            ));
        }
        return 1;
    }
    unsafe { real::<ClipCursorFn>(&REAL_CLIP_CURSOR[M])(rect) }
}

unsafe extern "system" fn system_parameters_info<const M: usize>(
    action: u32,
    param: u32,
    value: *mut c_void,
    save: u32,
) -> i32 {
    if changes_the_mouse(action) && crate::other_desktop::is_other() {
        if SWALLOWED_SETTINGS.fetch_add(1, Ordering::Relaxed) < 5 {
            report(&format!(
                "{} changed Windows' mouse settings ({action:#x}); left them as the user has them ({})",
                MODULES[M],
                Hold::OtherDesktop.why()
            ));
        }
        return 1;
    }
    unsafe {
        real::<SystemParametersInfoFn>(&REAL_SYSTEM_PARAMETERS_INFO[M])(action, param, value, save)
    }
}

unsafe extern "system" fn show_window<const M: usize>(hwnd: *mut c_void, cmd: i32) -> i32 {
    let show: ShowWindowFn = real(&REAL_SHOW_WINDOW[M]);
    if holding_back()
        && is_game_window(hwnd)
        && let Some(quiet) = without_activation(cmd)
    {
        // Down first, while it may still be hidden, so it never shows on top.
        // Our own call, so straight to user32.
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
            )
        };
        report(&format!(
            "{} showed the game window ({cmd}); shown behind, not activated",
            MODULES[M]
        ));
        return unsafe { show(hwnd, quiet) };
    }
    unsafe { show(hwnd, cmd) }
}

unsafe extern "system" fn set_window_pos<const M: usize>(
    hwnd: *mut c_void,
    after: isize,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    flags: u32,
) -> i32 {
    let set_pos: SetWindowPosFn = real(&REAL_SET_WINDOW_POS[M]);
    if holding_back() && is_game_window(hwnd) {
        let (after, flags) = kept_down(after, flags);
        return unsafe { set_pos(hwnd, after, x, y, cx, cy, flags) };
    }
    unsafe { set_pos(hwnd, after, x, y, cx, cy, flags) }
}

/// Points `module`'s import of `user32!name` at `replacement`, keeping what it
/// held in `real_store`. False when the module doesn't import it.
fn hook(
    module: *mut c_void,
    name: &str,
    replacement: *mut c_void,
    real_store: &AtomicPtr<c_void>,
) -> bool {
    let Some(slot) = (unsafe { pe::find_iat_slot(module as *mut u8, "USER32.dll", name) }) else {
        return false;
    };
    unsafe {
        real_store.store(*slot, Ordering::Release);
        // Left writable: HLAE hooks imports on this page too (#1059).
        crate::patch::write_pointer(slot, replacement, crate::patch::After::LeaveWritable)
    }
}

fn install_one<const M: usize>(module: *mut c_void) {
    // SetWindowPos first: show_window uses it.
    let mut hooked = Vec::new();
    if hook(
        module,
        "SetWindowPos",
        set_window_pos::<M> as *mut c_void,
        &REAL_SET_WINDOW_POS[M],
    ) {
        hooked.push("SetWindowPos");
    }
    if hook(
        module,
        "ShowWindow",
        show_window::<M> as *mut c_void,
        &REAL_SHOW_WINDOW[M],
    ) {
        hooked.push("ShowWindow");
    }
    if hook(
        module,
        "SetCursorPos",
        set_cursor_pos::<M> as *mut c_void,
        &REAL_SET_CURSOR_POS[M],
    ) {
        hooked.push("SetCursorPos");
    }
    if hook(
        module,
        "ClipCursor",
        clip_cursor::<M> as *mut c_void,
        &REAL_CLIP_CURSOR[M],
    ) {
        hooked.push("ClipCursor");
    }
    if M == CLIENT
        && hook(
            module,
            "SystemParametersInfoA",
            system_parameters_info::<M> as *mut c_void,
            &REAL_SYSTEM_PARAMETERS_INFO[M],
        )
    {
        hooked.push("SystemParametersInfoA");
    }
    report(&format!(
        "{}: {}",
        MODULES[M],
        if hooked.is_empty() {
            "imports none of them".to_string()
        } else {
            hooked.join(", ")
        }
    ));
}

/// Whether module `m` of the list is hooked in this session.
fn takes_part(m: usize) -> bool {
    m != CLIENT || crate::other_desktop::is_other()
}

/// Hooks every listed module that has loaded and isn't hooked yet. Cheap once
/// all are done; call it as often as convenient (the start-up watch, the
/// setting turning on, a game on another desktop).
pub fn install_loaded() {
    fn one<const M: usize>() {
        if !takes_part(M) || HOOKED[M].load(Ordering::Acquire) {
            return;
        }
        let name = format!("{}\0", MODULES[M]);
        let module = unsafe { GetModuleHandleA(name.as_ptr()) };
        if module.is_null() || HOOKED[M].swap(true, Ordering::AcqRel) {
            return;
        }
        install_one::<M>(module);
    }
    one::<0>();
    one::<1>();
    one::<2>();
    one::<3>();
    one::<CLIENT>();
}

/// Whether every module to hook in this session is hooked.
pub fn all_installed() -> bool {
    HOOKED
        .iter()
        .enumerate()
        .all(|(m, h)| !takes_part(m) || h.load(Ordering::Acquire))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_lose_their_activation_and_others_pass() {
        assert_eq!(without_activation(SW_SHOW), Some(SW_SHOWNA));
        assert_eq!(without_activation(SW_SHOWNORMAL), Some(SW_SHOWNOACTIVATE));
        assert_eq!(without_activation(SW_RESTORE), Some(SW_SHOWNOACTIVATE));
        assert_eq!(without_activation(0), None); // SW_HIDE
        assert_eq!(without_activation(6), None); // SW_MINIMIZE
    }

    #[test]
    fn a_move_to_the_top_goes_to_the_bottom_and_never_activates() {
        assert_eq!(kept_down(HWND_TOP, 0), (HWND_BOTTOM, SWP_NOACTIVATE));
        assert_eq!(kept_down(HWND_TOPMOST, 0), (HWND_BOTTOM, SWP_NOACTIVATE));
        // A move or resize that leaves the z-order alone stays one.
        assert_eq!(
            kept_down(HWND_TOP, SWP_NOZORDER | SWP_NOMOVE),
            (HWND_TOP, SWP_NOZORDER | SWP_NOMOVE | SWP_NOACTIVATE)
        );
    }

    #[test]
    fn every_module_has_its_slots() {
        assert_eq!(HOOKED.len(), MODULES.len());
        assert_eq!(REAL_SET_CURSOR_POS.len(), MODULES.len());
        assert_eq!(MODULES[CLIENT], "client.dll");
    }

    #[test]
    fn a_game_that_is_not_held_back_keeps_the_pointer() {
        assert!(!swallows_clip(None, true));
        assert!(!swallows_clip(None, false));
    }

    #[test]
    fn a_game_kept_behind_cannot_confine_the_pointer_but_can_free_it() {
        assert!(swallows_clip(Some(Hold::Behind), true));
        assert!(!swallows_clip(Some(Hold::Behind), false));
    }

    #[test]
    fn a_game_on_another_desktop_neither_confines_nor_frees_the_pointer() {
        assert!(swallows_clip(Some(Hold::OtherDesktop), true));
        assert!(swallows_clip(Some(Hold::OtherDesktop), false));
    }

    #[test]
    fn client_dll_takes_part_only_on_another_desktop() {
        assert!(crate::other_desktop::testing::on_another_desktop(
            "ds-test-client",
            || (0..N).all(takes_part)
        ));
        let _turn = crate::other_desktop::testing::my_turn();
        assert!((0..CLIENT).all(takes_part));
        assert!(!takes_part(CLIENT));
    }

    #[test]
    fn only_the_actions_that_change_the_mouse_count() {
        assert!(changes_the_mouse(SPI_SETMOUSE));
        assert!(changes_the_mouse(SPI_SETMOUSESPEED));
        // SPI_GETMOUSE and SPI_GETMOUSESPEED only read.
        assert!(!changes_the_mouse(0x3));
        assert!(!changes_the_mouse(0x70));
    }

    static REACHED_WINDOWS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "system" fn moved(_: i32, _: i32) -> i32 {
        REACHED_WINDOWS.fetch_add(1, Ordering::SeqCst);
        1
    }
    unsafe extern "system" fn clipped(_: *const c_void) -> i32 {
        REACHED_WINDOWS.fetch_add(1, Ordering::SeqCst);
        1
    }
    unsafe extern "system" fn set(_: u32, _: u32, _: *mut c_void, _: u32) -> i32 {
        REACHED_WINDOWS.fetch_add(1, Ordering::SeqCst);
        1
    }

    /// Makes every call on the pointer the game makes, through our functions,
    /// and returns how many of the four reached Windows (stand-ins here, so
    /// the real pointer never moves).
    fn reached_windows() -> u32 {
        REAL_SET_CURSOR_POS[CLIENT].store(moved as *mut c_void, Ordering::Release);
        REAL_CLIP_CURSOR[CLIENT].store(clipped as *mut c_void, Ordering::Release);
        REAL_SYSTEM_PARAMETERS_INFO[CLIENT].store(set as *mut c_void, Ordering::Release);
        REACHED_WINDOWS.store(0, Ordering::SeqCst);
        let area = [0i32, 0, 1280, 720];
        let mut acceleration = [0i32, 0, 1];
        unsafe {
            assert_eq!(set_cursor_pos::<CLIENT>(640, 360), 1);
            assert_eq!(clip_cursor::<CLIENT>(area.as_ptr().cast()), 1);
            assert_eq!(clip_cursor::<CLIENT>(std::ptr::null()), 1);
            assert_eq!(
                system_parameters_info::<CLIENT>(
                    SPI_SETMOUSE,
                    0,
                    acceleration.as_mut_ptr().cast(),
                    0
                ),
                1
            );
        }
        REACHED_WINDOWS.load(Ordering::SeqCst)
    }

    /// A lock or a mouse setting let through then would outlast the visit.
    #[test]
    fn while_the_user_looks_at_its_desktop_only_a_move_reaches_the_pointer() {
        let reached = crate::other_desktop::testing::on_another_desktop("ds-test-visit", || {
            crate::other_desktop::testing::LOOKED_AT.set(true);
            reached_windows()
        });
        assert_eq!(reached, 1);
    }

    #[test]
    fn a_game_on_another_desktop_never_reaches_the_pointer() {
        // One test, not two: both halves share the stand-ins and the counter.
        let hidden =
            crate::other_desktop::testing::on_another_desktop("ds-test-pointer", reached_windows);
        assert_eq!(hidden, 0);
        let _turn = crate::other_desktop::testing::my_turn();
        assert_eq!(
            reached_windows(),
            4,
            "on the ordinary desktop every call goes through"
        );
    }
}
