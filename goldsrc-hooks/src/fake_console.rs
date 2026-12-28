//! A fake engine whose console a test can read, for tests of what the hook
//! tells the player.

use std::ffi::{CStr, c_char};
use std::sync::Mutex;

use lock_recover::lock_or_recover;

use crate::engine::{self, ClEngineFuncsPartial};

static PRINTED: Mutex<String> = Mutex::new(String::new());

unsafe extern "C" fn print(text: *const c_char) {
    // Safety: `commands::console_print` hands over a NUL-terminated string.
    let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    lock_or_recover(&PRINTED).push_str(&text);
}

/// Stands in for every engine function but the console's print. It takes no
/// arguments and returns nothing, so a call through a slot of another
/// signature stops the test here.
unsafe extern "C" fn unexpected() {
    eprintln!("the fake console's engine was asked for something other than a print");
    std::process::abort();
}

/// What `f` prints to the console. It swaps the crate's engine table, so the
/// test runs in a process of its own (`own_process`).
pub(crate) fn printed_by(f: impl FnOnce()) -> String {
    // Every slot holds a function: the table's function pointers may not be
    // null.
    const SLOTS: usize = size_of::<ClEngineFuncsPartial>() / size_of::<usize>();
    let slots = Box::leak(Box::new([unexpected as *const () as usize; SLOTS]));
    let table = slots.as_mut_ptr().cast::<ClEngineFuncsPartial>();
    // Safety: a table of the right size, all its slots filled.
    unsafe { (*table).pfn_console_print = print };
    engine::set_engfuncs_for_test(table);
    f();
    engine::set_engfuncs_for_test(std::ptr::null_mut());
    std::mem::take(&mut *lock_or_recover(&PRINTED))
}
