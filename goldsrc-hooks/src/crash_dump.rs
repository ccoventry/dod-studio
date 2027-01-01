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
//! A filter that does that and then passes on to the one before it (a C
//! runtime's, a crash reporter's) would call ours again, so a second call on
//! the same thread goes straight to the filter that was in front before ours
//! ever was ([`FIRST_PREVIOUS`]), never round the loop again.
//!
//! The pre-Anniversary engine never lets a crash on its own thread get that
//! far: a handler of its own (`hl.exe`'s or `hw.dll`'s, on the faulting
//! thread's frame chain) takes the fault and closes the game quietly, so the
//! filter is never called (#2145's in-game test, 4 of 4 runs). So a fault
//! with a fatal-looking code on the engine's thread is dumped where
//! `crash.rs` first sees it ([`first_chance`]), while its stack is whole,
//! whatever the build. If the game then draws another frame, it survived
//! the fault: that dump is deleted, said so in the log, and the session's
//! dump is free again, at most [`MAX_SURVIVED`] times, since each costs the
//! game a pause of a few seconds. A crash before the first frame, or on
//! another thread, still goes through the filter.
//!
//! The faulting thread is the worst place to write a dump: it may hold the
//! heap's or the loader's lock, and `MiniDumpWriteDump` takes both. So a
//! thread of its own, started at load while nothing is wrong, waits on an
//! event; the filter hands it the exception and waits, at most
//! [`DUMP_WAIT_MS`] and only while that thread is alive, for it to finish.
//! On the faulting thread the filter stores two values and signals an
//! event, and takes no Rust lock; it allocates only to log a writer that
//! did not finish in time. A writer that died leaves that state for good,
//! and the per-frame check then looks at its event each frame, at no cost
//! worth counting.
//!
//! One dump per session ([`WRITTEN`]); a second thread that crashes while it
//! is written waits for it before ending the game. The dump's line names the
//! fault it is of (code and place), because `crash.rs` logs only some codes
//! and only its first few faults, so the `CRASH:` block above it may be
//! another fault's. Dumps are
//! `crash_<date>_<time>_<pid>.dmp` in the same folder as the freeze dumps,
//! the newest [`MAX_DUMPS`] kept: the writer prunes to one fewer when it
//! starts, so the session's own dump makes [`MAX_DUMPS`].

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Diagnostics::Debug::{
    EXCEPTION_POINTERS, LPTOP_LEVEL_EXCEPTION_FILTER, SetUnhandledExceptionFilter,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentThreadId, INFINITE, SetEvent, Sleep, WaitForMultipleObjects,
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

/// How often a second crashing thread looks whether the first one's dump is
/// written.
const SECOND_CRASH_POLL_MS: u32 = 50;

/// How many dumps of faults the game survived are deleted and the session's
/// dump freed again. Past this, a fault that repeats keeps no more dumps and
/// costs no more pauses.
const MAX_SURVIVED: u32 = 3;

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
/// The filter that was in front when [`start`] first put ours there: it was
/// set before ours, so it never passes back to ours. A call that came round
/// to ours again goes here.
static FIRST_PREVIOUS: AtomicUsize = AtomicUsize::new(0);
/// The id of the thread inside [`filter`] now, 0 for none.
static IN_FILTER: AtomicU32 = AtomicU32::new(0);
/// Set when [`first_chance`] asked for a dump of a fault on the engine's
/// thread: the next frame says the game survived it.
static FIRST_CHANCE_PENDING: AtomicBool = AtomicBool::new(false);
/// Set when the last wait for the writer ran out before it finished.
static TIMED_OUT: AtomicBool = AtomicBool::new(false);
/// The dumps of survived faults deleted so far this session.
static SURVIVED: AtomicU32 = AtomicU32::new(0);
/// The last dump written, for [`keep_filter`] to delete if the game survived
/// its fault. Only the writer's thread and the engine's thread take it,
/// never a faulting thread.
static LAST_DUMP: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);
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
            if let Some(before) = put_filter_in_front() {
                FIRST_PREVIOUS.store(before, Ordering::Release);
            }
        }
        Err(e) => unsafe {
            crate::debug::report(&format!("crash dump writer: could not start: {e}"))
        },
    }
}

/// Puts [`filter`] in front, keeping whatever was there to hand over to.
/// Returns that filter's address (0 for none) when it wasn't ours already.
fn put_filter_in_front() -> Option<usize> {
    // Safety: a valid filter function for the process's life.
    let before = unsafe { SetUnhandledExceptionFilter(Some(filter)) };
    let before = before.map_or(0, |f| f as *const () as usize);
    if before == filter as *const () as usize {
        return None;
    }
    PREVIOUS_FILTER.store(before, Ordering::Release);
    Some(before)
}

/// Checks every [`KEEP_FILTER_EVERY_FRAMES`] frames that our filter is still
/// in front, and puts it back (logging it) when something replaced it.
/// Called every frame on the engine thread by `commands::poll`.
pub fn keep_filter() {
    if FIRST_CHANCE_PENDING.load(Ordering::Acquire) && !WRITING.load(Ordering::Acquire) {
        forget_survived_dump();
    }
    if REQUEST.load(Ordering::Acquire).is_null()
        || !FRAMES
            .fetch_add(1, Ordering::Relaxed)
            .is_multiple_of(KEEP_FILTER_EVERY_FRAMES)
    {
        return;
    }
    if let Some(before) = put_filter_in_front() {
        unsafe {
            crate::debug::report(&format!(
                "crash dump writer: another unhandled-exception filter, at {}, had replaced ours; put back in front",
                crate::crash::describe_address(before)
            ))
        };
    }
}

/// Dumps a fault with a fatal-looking code where `crash.rs` first sees it,
/// when it is on the engine's thread (see the module doc). Called by
/// `crash.rs`'s vectored handler after its `CRASH:` block, never for a
/// fault inside that block's own logging. Like the filter, it takes no lock
/// on the faulting thread, and allocates only to log a writer that did not
/// finish.
pub fn first_chance(info: *mut EXCEPTION_POINTERS) {
    // Safety: returns the calling thread's id; cannot fail.
    let me = unsafe { GetCurrentThreadId() };
    if !dumps_first_chance(
        me,
        crate::hang::engine_thread_id(),
        SURVIVED.load(Ordering::Acquire),
    ) || WRITTEN.load(Ordering::Acquire)
    {
        return;
    }
    if write_for(info) != Asked::No {
        // Set after the wait: the engine's thread draws no frame before then.
        FIRST_CHANCE_PENDING.store(true, Ordering::Release);
    }
}

/// Whether a fault on thread `me` is dumped where it is first seen: on the
/// engine's thread (`engine`, 0 before its first frame), while fewer than
/// [`MAX_SURVIVED`] survived dumps have been deleted.
fn dumps_first_chance(me: u32, engine: u32, survived: u32) -> bool {
    engine != 0 && me == engine && survived < MAX_SURVIVED
}

/// The game drew a frame after [`first_chance`]'s dump, so it survived that
/// fault: deletes the dump, logs it, and frees the session's dump.
fn forget_survived_dump() {
    if !FIRST_CHANCE_PENDING.load(Ordering::Acquire) {
        return;
    }
    // A writer that outran the wait may still be writing it: look again
    // next frame. A dump it finishes later is deleted then.
    if TIMED_OUT.load(Ordering::Acquire) {
        let done = DONE.load(Ordering::Acquire);
        // Safety: a valid event handle `start` made; a zero wait only looks.
        if done.is_null() || unsafe { WaitForSingleObject(done, 0) } != WAIT_OBJECT_0 {
            return;
        }
        TIMED_OUT.store(false, Ordering::Release);
    }
    // The writer may hold it for a moment; this runs every frame, so wait
    // for none.
    let Ok(mut last) = LAST_DUMP.try_lock() else {
        return;
    };
    let dump = last.take();
    drop(last);
    FIRST_CHANCE_PENDING.store(false, Ordering::Release);
    let line = match &dump {
        Some(path) => match std::fs::remove_file(path) {
            Ok(()) => format!(
                "CRASH:   the game went on after this fault, so its dump {} was deleted",
                path.display()
            ),
            Err(e) => format!(
                "CRASH:   the game went on after this fault; its dump {} could not be deleted: {e}",
                path.display()
            ),
        },
        None => "CRASH:   the game went on after this fault".to_string(),
    };
    unsafe { crate::debug::report(&line) };
    SURVIVED.fetch_add(1, Ordering::AcqRel);
    WRITTEN.store(false, Ordering::Release);
}

/// Whether a crash's dump is being written now: the faulting thread is
/// waiting, and draws no frames meanwhile.
pub fn writing() -> bool {
    WRITING.load(Ordering::Acquire)
}

/// The unhandled-exception filter: dumps the fault once per session, then
/// hands over to the filter that was in front before.
unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
    // Safety: returns the calling thread's id; cannot fail.
    let me = unsafe { GetCurrentThreadId() };
    match IN_FILTER.compare_exchange(0, me, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => {
            if write_for(info.cast_mut()) == Asked::No {
                wait_for_other_dump();
            }
            let handed = unsafe { hand_over(PREVIOUS_FILTER.load(Ordering::Acquire), info) };
            IN_FILTER.store(0, Ordering::Release);
            handed
        }
        // Back in ours on the same thread: the filter we handed over to had
        // replaced ours and passed on to it. Going round again would never
        // end, so skip to the one that was there before ours.
        Err(owner) if owner == me => unsafe {
            hand_over(FIRST_PREVIOUS.load(Ordering::Acquire), info)
        },
        // Another thread is in ours, maybe waiting for its dump. Handing
        // over now would end the game half-way through writing it.
        Err(_) => {
            wait_for_other_dump();
            unsafe { hand_over(PREVIOUS_FILTER.load(Ordering::Acquire), info) }
        }
    }
}

/// Waits, at most [`DUMP_WAIT_MS`], while another thread's dump is being
/// written, so handing over (which ends the game) doesn't cut it short.
fn wait_for_other_dump() {
    let mut waited = 0;
    while WRITING.load(Ordering::Acquire) && waited < DUMP_WAIT_MS {
        // Safety: plain sleep.
        unsafe { Sleep(SECOND_CRASH_POLL_MS) };
        waited += SECOND_CRASH_POLL_MS;
    }
}

/// Calls the filter at `previous` (an address, 0 for none) with `info`.
///
/// Safety: `previous` is 0 or an address `SetUnhandledExceptionFilter`
/// returned, a filter with this signature that the process still has loaded.
unsafe fn hand_over(previous: usize, info: *const EXCEPTION_POINTERS) -> i32 {
    if previous == 0 {
        return CONTINUE_SEARCH;
    }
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
    // A crash on another thread can end the game mid-dump; nothing else
    // would ever delete what that leaves.
    crate::minidump::remove_unfinished(&CRASH_DUMPS);
    crate::minidump::prune(&CRASH_DUMPS);
    loop {
        // Safety: a valid event handle this module owns for the process's life.
        let woke = unsafe { WaitForSingleObject(request, INFINITE) };
        if woke != WAIT_OBJECT_0 {
            return;
        }
        let pointers = POINTERS.load(Ordering::Acquire);
        let info = ExceptionInfo {
            thread_id: THREAD_ID.load(Ordering::Acquire),
            pointers: pointers.cast(),
            client_pointers: 0,
        };
        let fault = unsafe { fault_of(pointers) };
        let line = match &dumper {
            None => "CRASH:   no dump: dbghelp.dll's MiniDumpWriteDump did not load".to_string(),
            Some(dumper) => match dumper.write(
                &CRASH_DUMPS,
                Some(&info),
                // Never here: a dump of a fault the game survives must not
                // delete a real crash's. The writer prunes when it starts.
                false,
            ) {
                Ok((path, bytes)) => {
                    let line = format!(
                        "CRASH:   dump {} ({:.1} MB)",
                        path.display(),
                        bytes as f64 / (1024.0 * 1024.0)
                    );
                    *LAST_DUMP
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(path);
                    line
                }
                Err(why) => format!("CRASH:   no dump: {why}"),
            },
        };
        unsafe { crate::debug::report(&with_fault(line, fault.as_deref())) };
        // Safety: as above.
        unsafe { SetEvent(done) };
    }
}

/// `<code> at <place>` for the fault in `pointers`, in the form `crash.rs`'s
/// `CRASH:` line has them, or `None` when there is no exception record.
///
/// Safety: `pointers` is null or the faulting thread's, which is waiting in
/// [`write_for`] and keeps them alive.
unsafe fn fault_of(pointers: *const EXCEPTION_POINTERS) -> Option<String> {
    if pointers.is_null() {
        return None;
    }
    let record = unsafe { (*pointers).ExceptionRecord };
    if record.is_null() {
        return None;
    }
    let code = unsafe { (*record).ExceptionCode } as u32;
    let address = unsafe { (*record).ExceptionAddress } as usize;
    Some(format!(
        "({code:#010x}) at {}",
        crate::crash::describe_address(address)
    ))
}

/// The dump's line with the fault it is of, `"<line>; fault (<code>) at
/// <place>"`, so a reader can tell whether the `CRASH:` block above is the
/// same fault (`tools/crash_report.py`, Studio's crash prompt).
fn with_fault(line: String, fault: Option<&str>) -> String {
    match fault {
        Some(fault) => format!("{line}; fault {fault}"),
        None => line,
    }
}

/// Has the writer dump this process at the fault in `pointers`, once per
/// session, and waits for it, at most [`DUMP_WAIT_MS`] and only while the
/// writer's thread is alive. Called on the faulting thread by [`filter`]
/// and [`first_chance`]. Says whether this call asked for the dump, and
/// whether the writer answered in time (its line says whether it wrote one).
fn write_for(pointers: *mut EXCEPTION_POINTERS) -> Asked {
    let request = REQUEST.load(Ordering::Acquire);
    let done = DONE.load(Ordering::Acquire);
    let writer = WRITER.load(Ordering::Acquire);
    if request.is_null() || done.is_null() || WRITTEN.swap(true, Ordering::AcqRel) {
        return Asked::No;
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
    TIMED_OUT.store(waited != WAIT_OBJECT_0, Ordering::Release);
    if waited != WAIT_OBJECT_0 {
        unsafe {
            crate::debug::report(&format!(
                "CRASH:   no dump: the writer did not finish (wait result {waited:#x}, up to {} s)",
                DUMP_WAIT_MS / 1000
            ))
        };
    }
    if waited == WAIT_OBJECT_0 {
        Asked::Answered
    } else {
        Asked::NotInTime
    }
}

/// What [`write_for`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    /// Nothing: no writer, or the session's dump was already asked for.
    No,
    /// Asked, and the writer answered within the wait.
    Answered,
    /// Asked, and the wait ran out first.
    NotInTime,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A filter that replaced ours and passes on to it, as a C runtime's or a
    /// crash reporter's does once `keep_filter` puts ours back in front.
    unsafe extern "system" fn passes_back(info: *const EXCEPTION_POINTERS) -> i32 {
        PASSED_BACK.fetch_add(1, Ordering::Relaxed);
        unsafe { filter(info) }
    }
    static PASSED_BACK: AtomicU32 = AtomicU32::new(0);

    #[test]
    fn a_filter_that_passes_back_to_ours_is_called_once() {
        // No `start`: no writer, so `write_for` does nothing.
        PREVIOUS_FILTER.store(passes_back as *const () as usize, Ordering::Release);
        FIRST_PREVIOUS.store(0, Ordering::Release);
        let handed = unsafe { filter(std::ptr::null()) };
        PREVIOUS_FILTER.store(0, Ordering::Release);
        assert_eq!(handed, CONTINUE_SEARCH);
        assert_eq!(PASSED_BACK.load(Ordering::Relaxed), 1);
        assert_eq!(IN_FILTER.load(Ordering::Acquire), 0);
    }

    #[test]
    fn only_the_engine_threads_faults_are_dumped_first_chance_up_to_the_cap() {
        assert!(dumps_first_chance(7, 7, 0));
        assert!(dumps_first_chance(7, 7, MAX_SURVIVED - 1));
        assert!(!dumps_first_chance(7, 7, MAX_SURVIVED));
        assert!(!dumps_first_chance(8, 7, 0), "another thread");
        assert!(!dumps_first_chance(0, 0, 0), "before the first frame");
    }

    #[test]
    fn a_survived_faults_dump_is_let_go_and_the_sessions_dump_freed() {
        // A path that isn't there: the delete fails and is logged, which
        // frees the session's dump all the same. The delete itself is
        // `remove_file`; the in-game test step checks it on disk.
        let dump = std::path::PathBuf::from("Z:\\no such folder\\crash_20261222_010203_1.dmp");
        // Nothing pending: nothing happens.
        *LAST_DUMP.lock().unwrap() = Some(dump.clone());
        forget_survived_dump();
        assert_eq!(LAST_DUMP.lock().unwrap().as_ref(), Some(&dump));
        WRITTEN.store(true, Ordering::Release);
        FIRST_CHANCE_PENDING.store(true, Ordering::Release);
        let before = SURVIVED.load(Ordering::Acquire);
        forget_survived_dump();
        assert!(LAST_DUMP.lock().unwrap().is_none());
        assert!(!WRITTEN.load(Ordering::Acquire));
        assert!(!FIRST_CHANCE_PENDING.load(Ordering::Acquire));
        assert_eq!(SURVIVED.load(Ordering::Acquire), before + 1);
    }

    #[test]
    fn the_dump_line_names_its_fault() {
        assert_eq!(
            with_fault(
                "CRASH:   dump x.dmp (1.0 MB)".to_string(),
                Some("(0xc0000005) at client.dll+0x225cc (0x1a225cc)")
            ),
            "CRASH:   dump x.dmp (1.0 MB); fault (0xc0000005) at client.dll+0x225cc (0x1a225cc)"
        );
        assert_eq!(
            with_fault("CRASH:   no dump: why".to_string(), None),
            "CRASH:   no dump: why"
        );
    }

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
