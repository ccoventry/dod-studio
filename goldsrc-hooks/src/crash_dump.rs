//! A minidump of the first crash in a session, next to the `CRASH:` block
//! `crash.rs` logs.
//!
//! `crash.rs` says where the game died, but a dump lets a debugger walk the
//! stack properly and read the engine's state, as `hang.rs`'s freeze dumps
//! already do. The faulting thread is the worst place to write one: it may
//! hold the heap's or the loader's lock, and `MiniDumpWriteDump` takes both.
//! So a thread of its own, started at load while nothing is wrong, waits on
//! an event; the fault handler hands it the exception and waits, at most
//! [`DUMP_WAIT_MS`], for it to finish. The handler itself only stores two
//! values and signals: no allocation, no lock.
//!
//! One dump per session ([`WRITTEN`]): a fault can repeat, and the first is
//! the one that matters. The crash recorder sees faults first-chance, so a
//! fault the game then handles itself also gets the session's dump; its
//! `CRASH:` block is followed by more log lines, as `crash_report.py`
//! already warns. Studio offers a dump only for a game that then closed.
//! Dumps are `crash_<date>_<time>_<pid>.dmp` in the same folder as the
//! freeze dumps, the newest [`MAX_DUMPS`] kept.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS;
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentThreadId, INFINITE, SetEvent, WaitForSingleObject,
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

/// The two auto-reset events: the handler sets `REQUEST`, the writer sets
/// `DONE`. Stored as addresses; null until [`start`] made them.
static REQUEST: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static DONE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// The fault being dumped: its exception pointers and thread.
static POINTERS: AtomicPtr<EXCEPTION_POINTERS> = AtomicPtr::new(std::ptr::null_mut());
static THREAD_ID: AtomicU32 = AtomicU32::new(0);
/// Set by the first crash that asks for a dump this session.
static WRITTEN: AtomicBool = AtomicBool::new(false);

/// Starts the dump writer's thread. Called once, by `crash::install`.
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
        Ok(_) => {
            DONE.store(done, Ordering::Release);
            REQUEST.store(request, Ordering::Release);
        }
        Err(e) => unsafe {
            crate::debug::report(&format!("crash dump writer: could not start: {e}"))
        },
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
/// session, and waits for it. Called on the faulting thread by `crash.rs`'s
/// handler, after its `CRASH:` block.
pub fn write_for(pointers: *mut EXCEPTION_POINTERS) {
    let request = REQUEST.load(Ordering::Acquire);
    let done = DONE.load(Ordering::Acquire);
    if request.is_null() || done.is_null() || WRITTEN.swap(true, Ordering::AcqRel) {
        return;
    }
    POINTERS.store(pointers, Ordering::Release);
    // Safety: returns the calling thread's id; cannot fail.
    THREAD_ID.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
    // Safety: valid event handles, made by `start`.
    let waited = unsafe {
        SetEvent(request);
        WaitForSingleObject(done, DUMP_WAIT_MS)
    };
    if waited != WAIT_OBJECT_0 {
        unsafe {
            crate::debug::report(&format!(
                "CRASH:   no dump: not finished after {} s",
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
}
