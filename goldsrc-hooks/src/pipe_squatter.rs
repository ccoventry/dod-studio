//! Another process that tries to make one of the hook's pipe names, for the
//! pipe servers' tests (#2265).
//!
//! A pipe made with room for more instances (`PIPE_UNLIMITED_INSTANCES`) is
//! what another program would make to take a name over: while it holds the
//! name, the hook's own create is the second instance, and Studio could reach
//! either one.

// Only the 32-bit pipe servers' tests use it.
#![cfg(target_arch = "x86")]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Pipes::{CreateNamedPipeW, PIPE_UNLIMITED_INSTANCES};

/// The longest [`Spinner::wait_for_a_try`] waits: far past any scheduling
/// delay, so only a squatter's thread that is stuck fails it.
const TRY_WAIT: Duration = Duration::from_secs(5);

/// A pipe instance the squatter made; closed when dropped.
pub struct Squatted(HANDLE);

impl Drop for Squatted {
    fn drop(&mut self) {
        // Safety: the instance this value made, closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// Makes an instance of `name` with `open_mode` (the server's own access, so
/// only the name decides) that leaves room for more; `None` while the name
/// is held so that no other instance can be made.
pub fn take(name: &str, open_mode: u32) -> Option<Squatted> {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // Safety: a NUL-terminated name and plain flags; the default descriptor.
    let pipe = unsafe {
        CreateNamedPipeW(
            wide.as_ptr(),
            open_mode,
            0,
            PIPE_UNLIMITED_INSTANCES,
            64,
            64,
            0,
            std::ptr::null(),
        )
    };
    (pipe != INVALID_HANDLE_VALUE).then_some(Squatted(pipe))
}

/// Tries [`take`] over and over on a thread of its own, until it gets the
/// name once (and lets it go at once, so the server under test is not left
/// talking to it) or is stopped.
///
/// A test that only starts it and stops it later can't tell that it tried
/// at all: on a busy machine its thread may not run before the clients are
/// done (`Ok(0)` tries, PR #2409's CI). [`Self::start`] waits for its first
/// try, and [`Self::wait_for_a_try`] for one more, so a test can make sure
/// it tried in each client's turn.
pub struct Spinner {
    stop: Arc<AtomicBool>,
    got_in: Arc<AtomicBool>,
    tries: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl Spinner {
    /// Starts trying `name` with `open_mode`, as [`take`].
    pub fn start(name: &str, open_mode: u32) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let got_in = Arc::new(AtomicBool::new(false));
        let tries = Arc::new(AtomicU64::new(0));
        let thread = {
            let (stop, got_in, tries) = (stop.clone(), got_in.clone(), tries.clone());
            let name = name.to_string();
            crate::threads::spawn("pipe_squatter", move || {
                while !stop.load(Ordering::Acquire) {
                    let made = take(&name, open_mode).is_some();
                    if made {
                        got_in.store(true, Ordering::Release);
                    }
                    // Counted once the try is over, so a count seen to go
                    // up is a try that has ended.
                    tries.fetch_add(1, Ordering::Release);
                    if made {
                        return;
                    }
                }
            })
            .expect("the squatter's thread starts")
        };
        let spinner = Self {
            stop,
            got_in,
            tries,
            thread: Some(thread),
        };
        spinner.wait_for_a_try();
        spinner
    }

    /// Waits until it has ended one more try than it had when called, or
    /// has made the name; panics after [`TRY_WAIT`] with neither.
    pub fn wait_for_a_try(&self) {
        let before = self.tries.load(Ordering::Acquire);
        let started = Instant::now();
        while self.tries.load(Ordering::Acquire) == before && !self.got_in() {
            assert!(
                started.elapsed() < TRY_WAIT,
                "the squatter made no try in {TRY_WAIT:?} ({before} tries so far)"
            );
            std::thread::yield_now();
        }
    }

    /// Whether a try has made the name so far.
    pub fn got_in(&self) -> bool {
        self.got_in.load(Ordering::Acquire)
    }

    /// Stops trying; how many tries were made, or `Err` with that count when
    /// one of them made the name.
    pub fn stop(mut self) -> Result<u64, u64> {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.join().expect("the squatter's thread ends");
        }
        let tries = self.tries.load(Ordering::Relaxed);
        if self.got_in() { Err(tries) } else { Ok(tries) }
    }
}
