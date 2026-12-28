//! The two shapes every `ds_*` setting takes in the hook DLL (#1204):
//!
//! - [`Cvar`]: the pointer the engine hands back when `commands/install.rs`
//!   registers a cvar. Null until then, and for good if the registration
//!   failed, so an unregistered setting reads as off (or as no value).
//! - [`Setting`]: a [`Cvar`] with a name and a fallback flag, the on/off it
//!   reads while the cvar isn't registered: the cvar's default.
//!
//! Both are read every frame from the engine's thread (`commands::poll`) and
//! from hot hooks, so a read is three atomic loads and one float load: on
//! x86 an `Acquire` load is a plain `mov`, the same instruction a
//! `Relaxed` load compiles to. No lock, no allocation.
//!
//! Once the client has shut down, every one of them reads as unregistered:
//! the engine frees the cvars on its way out, and a read after that crashed
//! the game as it quit (#1080, #2358). A [`Setting`] is then back at its
//! default, whatever the user had set. That covers our detours, which can
//! still run then. A thread of our own must not read a cvar at all, since the
//! engine can free it between the check and the read; it reads a copy the
//! engine's thread keeps (`hang::beat`).
//!
//! A pointer belongs to the client it was stored under
//! ([`crate::engine::client_life`]): if the engine ever starts the client
//! again, one kept from before stays unread until it is set again.

use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

use crate::engine::CvarSPartial;

/// Every pointer [`Cvar::set`] was given, so a test can see that each cvar
/// `install` registered ended up in a setting that reads it (#1771).
#[cfg(test)]
static STORED: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

/// The pointers [`Cvar::set`] has stored so far.
#[cfg(test)]
pub(crate) fn stored_pointers() -> Vec<usize> {
    STORED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// One registered engine cvar, or none yet.
pub struct Cvar {
    ptr: AtomicPtr<CvarSPartial>,
    /// The client `ptr` was registered with, [`NO_CLIENT`] for none.
    client: AtomicU32,
}

/// Never a running client's number, which is even.
const NO_CLIENT: u32 = u32::MAX;

impl Cvar {
    pub const fn new() -> Self {
        Self {
            ptr: AtomicPtr::new(std::ptr::null_mut()),
            client: AtomicU32::new(NO_CLIENT),
        }
    }

    /// Called by `commands/install.rs` once the cvar is registered.
    pub fn set(&self, cvar: *mut CvarSPartial) {
        #[cfg(test)]
        STORED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(cvar as usize);
        let client = crate::engine::client_life().unwrap_or(NO_CLIENT);
        self.ptr.store(cvar, Ordering::Release);
        self.client.store(client, Ordering::Release);
    }

    /// The cvar's value, or `None` while it isn't registered, which it also
    /// isn't once the client has shut down.
    #[inline]
    pub fn value(&self) -> Option<f32> {
        let cvar = self.ptr();
        if cvar.is_null() {
            return None;
        }
        // Safety: a non-null pointer is one `pfnRegisterVariable` returned
        // (or `pfnGetCvarPointer` found), and the engine keeps every cvar
        // until the client shuts down, when `ptr` turns null. Only `value` is
        // read, at its checked offset (`engine::CvarSPartial`).
        Some(unsafe { (*cvar).value })
    }

    /// Whether the cvar is non-zero, or `None` while it isn't registered.
    #[inline]
    pub fn try_on(&self) -> Option<bool> {
        self.value().map(|value| value != 0.0)
    }

    /// Whether the cvar is non-zero; off while it isn't registered.
    #[inline]
    pub fn on(&self) -> bool {
        self.try_on().unwrap_or(false)
    }

    /// The raw pointer, null while unregistered and once the client has shut
    /// down, for the few modules that write the cvar back or read a field
    /// other than `value`.
    #[inline]
    pub fn ptr(&self) -> *mut CvarSPartial {
        if crate::engine::client_life() != Some(self.client.load(Ordering::Acquire)) {
            return std::ptr::null_mut();
        }
        self.ptr.load(Ordering::Acquire)
    }
}

/// An on/off setting: its cvar or, when that couldn't be registered and once
/// the client has shut down, its default.
pub struct Setting {
    pub name: &'static str,
    /// What [`Setting::on`] reads while the cvar isn't registered: the cvar's
    /// default. Only tests change it.
    pub fallback: AtomicBool,
    pub cvar: Cvar,
}

impl Setting {
    pub const fn new(name: &'static str, on: bool) -> Self {
        Self {
            name,
            fallback: AtomicBool::new(on),
            cvar: Cvar::new(),
        }
    }

    /// Called by `commands/install.rs` once the cvar is registered.
    pub fn set_cvar(&self, cvar: *mut CvarSPartial) {
        self.cvar.set(cvar);
    }

    /// The cvar's value, or `None` while it isn't registered.
    #[inline]
    pub fn value(&self) -> Option<f32> {
        self.cvar.value()
    }

    #[inline]
    pub fn on(&self) -> bool {
        match self.cvar.try_on() {
            Some(on) => on,
            None => self.fallback.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine_cvar(value: f32) -> CvarSPartial {
        CvarSPartial {
            name: std::ptr::null(),
            string: std::ptr::null(),
            flags: 0,
            value,
            next: std::ptr::null_mut(),
        }
    }

    #[test]
    fn an_unregistered_cvar_is_off_with_no_value() {
        let cvar = Cvar::new();
        assert_eq!(cvar.value(), None);
        assert_eq!(cvar.try_on(), None);
        assert!(!cvar.on());
        assert!(cvar.ptr().is_null());
    }

    #[test]
    fn a_registered_cvar_reads_the_engines_value() {
        let mut engine = engine_cvar(0.0);
        let engine: *mut CvarSPartial = &mut engine;
        let cvar = Cvar::new();
        cvar.set(engine);
        assert_eq!(cvar.try_on(), Some(false));
        unsafe { (*engine).value = 2.0 };
        assert_eq!(cvar.value(), Some(2.0));
        assert!(cvar.on());
        // Any non-zero value is on, negative included, as `!= 0.0` always was.
        unsafe { (*engine).value = -1.0 };
        assert!(cvar.on());
    }

    /// The engine frees its cvars while the hook's own threads still run
    /// (#2358), and no test can free one under them, so their source is read.
    #[test]
    fn the_hooks_own_threads_never_read_a_cvar() {
        for (source, start) in [
            (include_str!("hang.rs"), "\nfn watch("),
            (include_str!("hang.rs"), "\nfn watched_threshold("),
            (include_str!("hlae_window.rs"), "\nfn watch_start("),
        ] {
            let source = source.replace('\r', "");
            let body = source
                .split(start)
                .nth(1)
                .and_then(|rest| rest.split("\n}\n").next())
                .unwrap_or_else(|| panic!("no {start:?}"));
            for read in ["CVAR", "wanted()", ".value()"] {
                assert!(!body.contains(read), "{start:?} reads a cvar: {read}");
            }
        }
    }

    #[test]
    fn a_setting_follows_its_fallback_until_the_cvar_is_registered() {
        let mut engine = engine_cvar(0.0);
        let engine: *mut CvarSPartial = &mut engine;
        let setting = Setting::new("ds_test_setting", true);
        assert!(setting.on());
        setting.fallback.store(false, Ordering::Relaxed);
        assert!(!setting.on());
        setting.fallback.store(true, Ordering::Relaxed);
        setting.set_cvar(engine);
        assert!(!setting.on(), "the cvar wins once it's registered");
        unsafe { (*engine).value = 1.0 };
        assert!(setting.on());
    }
}
