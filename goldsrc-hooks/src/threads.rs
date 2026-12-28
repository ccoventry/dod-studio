//! Starting the hook's own threads (#2168).
//!
//! [`spawn`] uses `std::thread::Builder::spawn`, never `std::thread::spawn`:
//! `thread::spawn` panics when Windows can't create the thread, and a panic in
//! the hook ends `hl.exe` (`panic = "abort"`); a 32-bit game low on address
//! space (HD textures) is where that happens. The caller logs the error and
//! puts back whatever it set up for the thread. `source-checks/tests/hook_threads.rs`
//! keeps `thread::spawn` and `thread::scope` out of the hook's own code.

use std::io;
use std::thread::JoinHandle;

/// Starts `f` on a new thread called `name`, or returns why Windows couldn't
/// make it. In a test inside [`failing`], it always fails.
pub fn spawn<F, T>(name: &str, f: F) -> io::Result<JoinHandle<T>>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let builder = std::thread::Builder::new().name(name.to_string());
    #[cfg(test)]
    let builder = if testing::FAILING.get() {
        testing::REFUSED.set(testing::REFUSED.get() + 1);
        // A stack no process can reserve (all but 1 MB of the address space,
        // even a large-address-aware 32-bit one's), yet far enough below
        // `usize::MAX` that rounding it up to a page doesn't wrap to zero,
        // which means the default: Windows refuses the thread, so the real
        // failure path runs, error and all.
        builder.stack_size(usize::MAX - (1 << 20))
    } else {
        builder
    };
    builder.spawn(f)
}

/// Runs `f` with every [`spawn`] on this thread failing, and returns its
/// result and how many spawns were refused.
#[cfg(test)]
pub fn failing<R>(f: impl FnOnce() -> R) -> (R, usize) {
    testing::FAILING.set(true);
    testing::REFUSED.set(0);
    let result = f();
    testing::FAILING.set(false);
    (result, testing::REFUSED.get())
}

#[cfg(test)]
mod testing {
    use std::cell::Cell;

    thread_local! {
        pub static FAILING: Cell<bool> = const { Cell::new(false) };
        pub static REFUSED: Cell<usize> = const { Cell::new(0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spawn_runs_its_thread_under_its_name() {
        let name = spawn("ds_test_thread", || {
            std::thread::current().name().map(str::to_string)
        })
        .unwrap()
        .join()
        .unwrap();
        assert_eq!(name.as_deref(), Some("ds_test_thread"));
    }

    #[test]
    fn a_spawn_inside_failing_returns_an_error_and_drops_its_closure() {
        let (sender, receiver) = std::sync::mpsc::channel::<()>();
        let (result, refused) = failing(|| spawn("ds_test_thread", move || drop(sender)));
        assert!(result.is_err());
        assert_eq!(refused, 1);
        // The closure, and the sender it held, went with the error.
        assert!(receiver.recv().is_err());
        // Outside `failing`, spawns work again.
        assert!(spawn("ds_test_thread", || ()).unwrap().join().is_ok());
    }
}
