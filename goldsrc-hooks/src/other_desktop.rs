//! Whether the game runs on another Windows desktop than the one in use.
//!
//! A program can be started on a desktop of its own (`CreateDesktop`), where
//! nobody sees it. The mouse is not kept apart, though: `ClipCursor` and the
//! mouse settings belong to the window station, which such a desktop shares
//! with the user's. A game alone on its desktop believes it is in front,
//! confines the pointer to its window as usual, and the user's pointer is
//! stuck in that box, also after the game was ended.
//!
//! So a game started on such a desktop has its calls on the pointer swallowed
//! (`behind_imports`). It needs no setting. A confinement and a change of the
//! mouse settings are refused there for good ([`is_other`]), also while the
//! user looks at that desktop: they outlast the visit, and nothing would undo
//! them. A move of the pointer is refused only while another desktop is in use
//! ([`elsewhere`]), so the game can still be aimed with the mouse on its own.
//!
//! On the ordinary desktop, `Default`, nothing changes and nothing is hooked:
//! [`is_other`] is settled once, from the desktop's name, as the DLL starts.
//! The lock screen and Windows' own permission prompt have desktops of their
//! own too, so asking only "does mine take input?" would have changed how a
//! game on `Default` behaves around them. Windows' Task View desktops are all
//! on `Default`; `ds_capture_stay_behind` is what keeps the game off the mouse
//! there.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The desktop a user's programs run on.
const ORDINARY: &str = "Default";

/// Set once at start: the game's desktop isn't [`ORDINARY`].
static OTHER: AtomicBool = AtomicBool::new(false);

/// How long to wait at most for every module that touches the pointer to load,
/// and how often to look. The first call on the pointer comes once the game's
/// window is up, long after its modules loaded.
const INSTALL_WATCH: Duration = Duration::from_secs(120);
const INSTALL_EVERY: Duration = Duration::from_millis(5);

const UOI_NAME: i32 = 2;
const UOI_IO: i32 = 6;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetThreadDesktop(thread: u32) -> *mut c_void;
    fn GetUserObjectInformationW(
        object: *mut c_void,
        index: i32,
        info: *mut c_void,
        length: u32,
        needed: *mut u32,
    ) -> i32;
}

fn report(line: &str) {
    unsafe { crate::debug::report(&format!("other_desktop: {line}")) };
}

/// The calling thread's desktop. The handle needs no closing.
fn own_desktop() -> *mut c_void {
    unsafe { GetThreadDesktop(windows_sys::Win32::System::Threading::GetCurrentThreadId()) }
}

/// The name of the calling thread's desktop, or `None` when Windows won't say.
fn own_name() -> Option<String> {
    name_of(own_desktop())
}

fn name_of(desktop: *mut c_void) -> Option<String> {
    let mut name = [0u16; 256];
    let mut needed = 0;
    let ok = unsafe {
        GetUserObjectInformationW(
            desktop,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            size_of_val(&name) as u32,
            &mut needed,
        )
    };
    let length = name.iter().position(|&c| c == 0)?;
    (ok != 0).then(|| String::from_utf16_lossy(&name[..length]))
}

/// Whether the calling thread's desktop is the one the user's mouse and
/// keyboard go to. No answer counts as no.
fn takes_input() -> bool {
    let mut input = 0i32;
    let mut needed = 0;
    let ok = unsafe {
        GetUserObjectInformationW(
            own_desktop(),
            UOI_IO,
            (&raw mut input).cast(),
            size_of::<i32>() as u32,
            &mut needed,
        )
    };
    ok != 0 && input != 0
}

fn is_ordinary(name: &str) -> bool {
    name.eq_ignore_ascii_case(ORDINARY)
}

/// Whether the game was started on a desktop of its own. One atomic load.
pub fn is_other() -> bool {
    OTHER.load(Ordering::Acquire)
}

/// Whether the game is on another desktop than the one in use now, so that a
/// move of the pointer can't be meant. False at once on the ordinary
/// desktop; on another one it asks Windows each time, since the user can
/// switch to it.
pub fn elsewhere() -> bool {
    is_other() && !in_use()
}

/// [`takes_input`], or what a test says in its place: no test can bring a
/// desktop of its own in front of the user.
fn in_use() -> bool {
    #[cfg(test)]
    if testing::LOOKED_AT.get() {
        return true;
    }
    takes_input()
}

/// Settles [`is_other`] from the name of the game's desktop, and logs which it is
/// unless it is the ordinary one.
fn settle(name: Option<&str>) {
    let Some(name) = name else {
        report("Windows didn't name the game's desktop; taken for the ordinary one");
        return;
    };
    if is_ordinary(name) {
        return;
    }
    OTHER.store(true, Ordering::Release);
    report(&format!(
        "the game runs on a desktop of its own, \"{name}\": it can't confine the pointer or change the mouse settings, nor move the pointer while another desktop is in use"
    ));
}

/// Looks up the game's desktop and, when it isn't the ordinary one, hooks the
/// game's calls on the pointer from a thread of its own. Called once, from the
/// DLL's worker thread, before the game opens its window.
pub fn guard_pointer_if_other() {
    settle(own_name().as_deref());
    if !is_other() {
        return;
    }
    crate::behind_imports::install_loaded();
    if let Err(e) = crate::threads::spawn("ds_other_desktop", install_as_modules_load) {
        report(&format!(
            "the thread that waits for the game's modules did not start ({e}); the game may take the pointer"
        ));
    }
}

fn install_as_modules_load() {
    let started = Instant::now();
    while !crate::behind_imports::all_installed() {
        if started.elapsed() > INSTALL_WATCH {
            report("not every module that touches the pointer has loaded; no longer waiting");
            return;
        }
        std::thread::sleep(INSTALL_EVERY);
        crate::behind_imports::install_loaded();
    }
    report(&format!(
        "the game's calls on the pointer are all held back, {} ms in",
        started.elapsed().as_millis()
    ));
}

/// A second desktop for tests, and code run on it.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateDesktopW(
            name: *const u16,
            device: *const u16,
            mode: *const c_void,
            flags: u32,
            access: u32,
            security: *const c_void,
        ) -> *mut c_void;
        fn SetThreadDesktop(desktop: *mut c_void) -> i32;
        fn CloseDesktop(desktop: *mut c_void) -> i32;
    }

    const GENERIC_ALL: u32 = 0x1000_0000;
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Held by every test that sets or reads what decides about the pointer
    /// ([`OTHER`], `behind_imports::STARTING_BEHIND`): tests run side by side.
    pub fn my_turn() -> std::sync::MutexGuard<'static, ()> {
        lock_recover::lock_or_recover(&TURN)
    }

    thread_local! {
        /// Whether this thread's desktop counts as the one in use.
        pub static LOOKED_AT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Back to the ordinary desktop, also when a test fails in between.
    struct BackToOrdinary;

    impl Drop for BackToOrdinary {
        fn drop(&mut self) {
            OTHER.store(false, Ordering::Release);
        }
    }

    /// Runs `f` on a thread whose desktop is a new one called `name`, which
    /// never takes input, settled the way the DLL does as it starts.
    pub fn on_another_desktop<T: Send + 'static>(
        name: &str,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let _turn = my_turn();
        let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        std::thread::spawn(move || {
            let desktop = unsafe {
                CreateDesktopW(
                    wide.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    GENERIC_ALL,
                    std::ptr::null(),
                )
            };
            assert!(!desktop.is_null(), "no second desktop");
            assert_ne!(unsafe { SetThreadDesktop(desktop) }, 0);
            let _back = BackToOrdinary;
            settle(own_name().as_deref());
            let result = f();
            // Refused while this thread is still on it; it goes with the
            // process at the latest.
            unsafe { CloseDesktop(desktop) };
            result
        })
        .join()
        .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_ordinary_desktop_is_ordinary() {
        assert!(is_ordinary("Default"));
        assert!(is_ordinary("default"));
        assert!(!is_ordinary("dod-r2"));
        assert!(!is_ordinary(""));
        assert!(!is_ordinary("Default2"));
    }

    #[test]
    fn a_game_on_the_ordinary_desktop_or_an_unnamed_one_changes_nothing() {
        let _turn = testing::my_turn();
        settle(Some("Default"));
        settle(None);
        assert!(!is_other());
        assert!(!elsewhere());
    }

    #[test]
    fn a_new_desktop_is_named_and_takes_no_input() {
        let (name, input, elsewhere) = testing::on_another_desktop("ds-test-desktop", || {
            (own_name(), takes_input(), elsewhere())
        });
        assert_eq!(name.as_deref(), Some("ds-test-desktop"));
        assert!(!input);
        assert!(elsewhere);
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> *mut c_void;
        fn CloseDesktop(desktop: *mut c_void) -> i32;
    }

    /// Windows' other way to say which desktop is in use. Where there is none
    /// to open (a service's session), neither way may claim one.
    #[test]
    fn the_desktop_in_use_takes_input() {
        const DESKTOP_READOBJECTS: u32 = 1;
        let input = unsafe { OpenInputDesktop(0, 0, DESKTOP_READOBJECTS) };
        let in_use = (!input.is_null()).then(|| name_of(input)).flatten();
        if !input.is_null() {
            unsafe { CloseDesktop(input) };
        }
        assert_eq!(takes_input(), in_use.is_some() && in_use == own_name());
    }
}
