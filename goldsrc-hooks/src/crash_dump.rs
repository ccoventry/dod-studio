//! A minidump of a crash that ends the game, next to the `CRASH:` block
//! `crash.rs` logs.
//!
//! `crash.rs` says where the game died, but a dump lets a debugger walk the
//! stack properly and read the engine's state, as `hang.rs`'s freeze dumps
//! already do.
//!
//! The dump is written from the process's unhandled-exception filter, not
//! from `crash.rs`'s vectored handler: the vectored handler sees every fault
//! first-chance, including ones the engine or a driver then handles, and
//! writing a dump there would stall the game for a fault it survives. Only a
//! fault nothing handled reaches the filter. GoldSrc sets its own filter and
//! exits quietly from it, so ours goes in front of it and hands over to it
//! once the dump is written. Something that sets a filter after ours would
//! push it out, so [`keep_filter`] puts it back in front every few seconds.
//!
//! The faulting thread is the worst place to write a dump: it may hold the
//! heap's or the loader's lock, and `MiniDumpWriteDump` takes both. So a
//! thread of its own, started at load while nothing is wrong, waits on an
//! event; the filter hands it the exception and waits, at most
//! [`DUMP_WAIT_MS`] and only while that thread is alive, for it to finish.
//! On the faulting thread the filter stores two values and signals an
//! event: it allocates nothing and takes no Rust lock.
//!
//! One dump per session ([`WRITTEN`]). Dumps are
//! `crash_<date>_<time>_<pid>.dmp` in the same folder as the freeze dumps,
//! the newest [`MAX_DUMPS`] kept.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Diagnostics::Debug::{
    EXCEPTION_POINTERS, LPTOP_LEVEL_EXCEPTION_FILTER, SetUnhandledExceptionFilter,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentThreadId, INFINITE, SetEvent, WaitForMultipleObjects,
    WaitForSingleObject,
};

use crate::minidump::{DumpKind, Dumper, ExceptionInfo};

/// A crash's dump: the newest [`MAX_DUMPS`] are kept.
const CRASH_DUMPS: DumpKind = DumpKind {
    prefix: "crash_",
    keep: MAX_DUMPS,
};
const MAX_DUMPS: usize = 5;

/// How long the faulting thread waits for the dump. A dump of the game is a
/// few seconds at most; past this, something is stuck and the game should
/// be let go.
const DUMP_WAIT_MS: u32 = 20_000;

/// `EXCEPTION_CONTINUE_SEARCH`: let the next filter, or Windows, decide.
const CONTINUE_SEARCH: i32 = 0;

/// Frames between two checks that our filter is still in front.
const KEEP_FILTER_EVERY_FRAMES: u32 = 600;

/// The two auto-reset events, the filter sets `REQUEST` and the writer
/// `DONE`, and the writer's thread handle. Null until [`start`] made them.
static REQUEST: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static DONE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static WRITER: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// The fault being dumped: its exception pointers and thread.
static POINTERS: AtomicPtr<EXCEPTION_POINTERS> = AtomicPtr::new(std::ptr::null_mut());
static THREAD_ID: AtomicU32 = AtomicU32::new(0);
/// Set by the first crash that asks for a dump this session.
static WRITTEN: AtomicBool = AtomicBool::new(false);
/// Set while the faulting thread waits for its dump, so the hang watchdog
/// doesn't take the wait for a freeze.
static WRITING: AtomicBool = AtomicBool::new(false);
/// The filter that was in front before ours (an address, 0 for none), which
/// ours hands over to.
static PREVIOUS_FILTER: AtomicUsize = AtomicUsize::new(0);
/// Frames since the last [`keep_filter`] check.
static FRAMES: AtomicU32 = AtomicU32::new(0);

/// Starts the dump writer's thread and puts our filter in front. Called
/// once, by `crash::install`.
pub fn start() {
    // Safety: unnamed auto-reset events, initially unset; null on failure.
    let request = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    let done = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    if request.is_null() || done.is_null() {
        unsafe { crate::debug::report("crash dump writer: could not create its events") };
        return;
    }
    let (request_addr, done_addr) = (request as usize, done as usize);
    let spawned = std::thread::Builder::new()
        .name("ds-crash-dump".into())
        .spawn(move || writer(request_addr, done_addr));
    match spawned {
        Ok(handle) => {
            use std::os::windows::io::IntoRawHandle;
            // The raw handle stays open for the process's life, so the
            // filter can tell whether the writer is still there.
            WRITER.store(handle.into_raw_handle(), Ordering::Release);
            DONE.store(done, Ordering::Release);
            REQUEST.store(request, Ordering::Release);
            put_filter_in_front();
        }
        Err(e) => unsafe {
            crate::debug::report(&format!("crash dump writer: could not start: {e}"))
        },
    }
}

/// Puts [`filter`] in front, keeping whatever was there to hand over to.
/// Returns whether something else had taken its place.
fn put_filter_in_front() -> bool {
    // Safety: a valid filter function for the process's life.
    let before = unsafe { SetUnhandledExceptionFilter(Some(filter)) };
    let before = before.map_or(0, |f| f as *const () as usize);
    if before == filter as *const () as usize {
        return false;
    }
    PREVIOUS_FILTER.store(before, Ordering::Release);
    true
}

/// Checks every [`KEEP_FILTER_EVERY_FRAMES`] frames that our filter is still
/// in front, and puts it back (logging it) when something replaced it.
/// Called every frame on the engine thread by `commands::poll`.
pub fn keep_filter() {
    if REQUEST.load(Ordering::Acquire).is_null()
        || !FRAMES
            .fetch_add(1, Ordering::Relaxed)
            .is_multiple_of(KEEP_FILTER_EVERY_FRAMES)
    {
        return;
    }
    if put_filter_in_front() {
        unsafe {
            crate::debug::report(
                "crash dump writer: another unhandled-exception filter had replaced ours; put back in front",
            )
        };
    }
}

/// Whether a crash's dump is being written now: the faulting thread is
/// waiting, and draws no frames meanwhile.
pub fn writing() -> bool {
    WRITING.load(Ordering::Acquire)
}

/// The unhandled-exception filter: dumps the fault once per session, then
/// hands over to the filter that was in front before.
unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
    write_for(info.cast_mut());
    let previous = PREVIOUS_FILTER.load(Ordering::Acquire);
    if previous == 0 {
        return CONTINUE_SEARCH;
    }
    // Safety: the address `SetUnhandledExceptionFilter` returned, a filter
    // with this signature that the process still has loaded.
    let previous: LPTOP_LEVEL_EXCEPTION_FILTER = unsafe { std::mem::transmute(previous) };
    match previous {
        Some(previous) => unsafe { previous(info) },
        None => CONTINUE_SEARCH,
    }
}

/// The writer's thread: loads `MiniDumpWriteDump` now, while nothing is
/// wrong, then writes one dump each time it is asked. The handles travel as
/// addresses because a raw pointer isn't `Send`.
fn writer(request: usize, done: usize) {
    let request = request as HANDLE;
    let done = done as HANDLE;
    let dumper = Dumper::load();
    loop {
        // Safety: a valid event handle this module owns for the process's life.
        let woke = unsafe { WaitForSingleObject(request, INFINITE) };
        if woke != WAIT_OBJECT_0 {
            return;
        }
        let info = ExceptionInfo {
            thread_id: THREAD_ID.load(Ordering::Acquire),
            pointers: POINTERS.load(Ordering::Acquire).cast(),
            client_pointers: 0,
        };
        let line = match &dumper {
            None => "CRASH:   no dump: dbghelp.dll's MiniDumpWriteDump did not load".to_string(),
            Some(dumper) => match dumper.write(&CRASH_DUMPS, Some(&info)) {
                Ok((path, bytes)) => format!(
                    "CRASH:   dump {} ({:.1} MB)",
                    path.display(),
                    bytes as f64 / (1024.0 * 1024.0)
                ),
                Err(why) => format!("CRASH:   no dump: {why}"),
            },
        };
        unsafe { crate::debug::report(&line) };
        // Safety: as above.
        unsafe { SetEvent(done) };
    }
}

/// Has the writer dump this process at the fault in `pointers`, once per
/// session, and waits for it, at most [`DUMP_WAIT_MS`] and only while the
/// writer's thread is alive. Called on the faulting thread by [`filter`].
fn write_for(pointers: *mut EXCEPTION_POINTERS) {
    let request = REQUEST.load(Ordering::Acquire);
    let done = DONE.load(Ordering::Acquire);
    let writer = WRITER.load(Ordering::Acquire);
    if request.is_null() || done.is_null() || WRITTEN.swap(true, Ordering::AcqRel) {
        return;
    }
    POINTERS.store(pointers, Ordering::Release);
    // Safety: returns the calling thread's id; cannot fail.
    THREAD_ID.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
    WRITING.store(true, Ordering::Release);
    let waits = [done, writer];
    // Safety: valid handles made by `start`. Either the dump finishing or
    // the writer's thread ending (it faulted too) ends the wait.
    let waited = unsafe {
        SetEvent(request);
        WaitForMultipleObjects(2, waits.as_ptr(), 0, DUMP_WAIT_MS)
    };
    WRITING.store(false, Ordering::Release);
    if waited != WAIT_OBJECT_0 {
        unsafe {
            crate::debug::report(&format!(
                "CRASH:   no dump: the writer did not finish (wait result {waited:#x}, up to {} s)",
                DUMP_WAIT_MS / 1000
            ))
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_dumps_have_their_own_prefix() {
        let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
        t.wYear = 2026;
        t.wMonth = 12;
        t.wDay = 20;
        t.wHour = 9;
        t.wMinute = 5;
        t.wSecond = 7;
        assert_eq!(
            crate::minidump::dump_file_name(CRASH_DUMPS.prefix, &t, 42),
            "crash_20261220_090507_42.dmp"
        );
    }

    #[test]
    fn without_the_writer_a_fault_waits_for_nothing() {
        // Not started in a test: no events, so nothing waits.
        assert!(REQUEST.load(Ordering::Acquire).is_null());
        write_for(std::ptr::null_mut());
        assert!(!writing());
    }
}
