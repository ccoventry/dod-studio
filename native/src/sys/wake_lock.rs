//! Keeps the PC from going to sleep while a render batch runs.
//!
//! Windows keeps the request per thread (`SetThreadExecutionState`): it
//! stands until the thread that made it withdraws it or ends. A render batch
//! starts and ends on whichever of the app's worker threads is free, so the
//! request made on one was withdrawn on another, which does nothing, and the
//! PC stayed awake until Studio closed. The lock is therefore taken
//! and dropped on a thread of its own.

use std::sync::mpsc;
use std::thread::JoinHandle;

/// The PC stays awake (its screen may still turn off) until this is dropped,
/// on any thread.
pub struct RenderWakeLock {
    /// Dropping it is what tells `holder` to let go. `None` once dropped.
    release: Option<mpsc::Sender<()>>,
    /// The thread that holds the request. `None` once joined.
    holder: Option<JoinHandle<()>>,
}

impl Drop for RenderWakeLock {
    fn drop(&mut self) {
        self.release = None;
        if let Some(holder) = self.holder.take() {
            // An `Err` is the holder's panic, which has reported itself; the
            // request ended with its thread.
            let _ = holder.join();
        }
    }
}

/// Asks Windows to keep the PC awake for a render batch. `None` when it
/// refuses, or no thread could be started to hold the request.
pub fn hold_render_wake_lock() -> Option<RenderWakeLock> {
    hold_on_own_thread(|| {
        keepawake::Builder::default()
            .display(false)
            .idle(true)
            .sleep(true)
            .create()
            .ok()
    })
}

/// Runs `take` on a new thread and keeps what it returns there until the lock
/// is dropped, so it is made and dropped on one thread. `None` when `take`
/// gave nothing.
fn hold_on_own_thread<T>(
    take: impl FnOnce() -> Option<T> + Send + 'static,
) -> Option<RenderWakeLock> {
    let (release, released) = mpsc::channel::<()>();
    let (taken, was_taken) = mpsc::channel::<bool>();
    let holder = std::thread::Builder::new()
        .name("render-wake-lock".to_string())
        .spawn(move || {
            let held = take();
            let _ = taken.send(held.is_some());
            if held.is_some() {
                // Nothing is ever sent: this returns when the sender drops.
                let _ = released.recv();
            }
            drop(held);
        })
        .ok()?;
    let lock = RenderWakeLock {
        release: Some(release),
        holder: Some(holder),
    };
    was_taken.recv().unwrap_or(false).then_some(lock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::thread::ThreadId;

    /// Stands in for the wake request: notes the thread it is dropped on.
    struct Request(Arc<Mutex<Option<ThreadId>>>);

    impl Drop for Request {
        fn drop(&mut self) {
            *self.0.lock().unwrap() = Some(std::thread::current().id());
        }
    }

    /// A batch that starts on one worker thread and ends on another, as
    /// renders do: Windows ignores a release from any thread but the one
    /// that asked.
    #[test]
    fn a_lock_dropped_on_another_thread_is_released_on_the_one_that_took_it() {
        let taken_on = Arc::new(Mutex::new(None));
        let dropped_on = Arc::new(Mutex::new(None));
        let lock = hold_on_own_thread({
            let (taken_on, dropped_on) = (taken_on.clone(), dropped_on.clone());
            move || {
                *taken_on.lock().unwrap() = Some(std::thread::current().id());
                Some(Request(dropped_on))
            }
        })
        .expect("a lock");
        assert_eq!(*dropped_on.lock().unwrap(), None, "let go while held");

        std::thread::spawn(move || drop(lock)).join().unwrap();

        let taken_on = *taken_on.lock().unwrap();
        assert!(taken_on.is_some());
        // Already released: the drop waits for it.
        assert_eq!(*dropped_on.lock().unwrap(), taken_on);
    }

    #[test]
    fn a_refused_request_is_no_lock() {
        assert!(hold_on_own_thread(|| None::<Request>).is_none());
    }
}
