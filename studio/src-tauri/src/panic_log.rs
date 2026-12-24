//! Says *why* Studio closed when the cause was a panic.
//!
//! Release builds use `panic = "abort"` (workspace `Cargo.toml`), so a panic
//! in any command or worker thread ends Studio on the spot, and a release
//! build has no console to print it to. Before this, the activity log showed
//! only that the session stopped. The hook writes one line with the message,
//! the source location and the thread, then hands over to the hook that was
//! there before (the default one prints to the console in a dev build). It
//! only logs; the abort still happens. `goldsrc-hooks/src/panic_log.rs` does
//! the same in the game.

use std::panic::PanicHookInfo;

use crate::messages;

/// Installs the hook. Called once, first thing in `run`.
pub fn install() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Not `log_markdown`: this thread may already hold its lock.
        native::log_markdown_from_panic(&describe(info));
        previous(info);
    }));
}

/// The activity-log line for a panic: its message, where it happened and
/// on which thread.
fn describe(info: &PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or(messages::PANIC_NO_MESSAGE);
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
    let thread = std::thread::current();
    messages::studio_panicked(
        message,
        location.as_deref().unwrap_or(messages::PANIC_NO_LOCATION),
        thread.name().unwrap_or(messages::PANIC_UNNAMED_THREAD),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// The panic hook is process-wide: tests that swap it hold this.
    static HOOK_GUARD: Mutex<()> = Mutex::new(());

    /// What `describe` makes of a real panic, caught on a test thread.
    fn described(f: impl FnOnce() + Send + 'static) -> String {
        // Hold the guard while the hook is swapped, and only record the probe
        // thread's panic so another test's panic (an assertion failing
        // elsewhere) can't overwrite or be swallowed by it.
        let _guard = HOOK_GUARD.lock().unwrap_or_else(|e| e.into_inner());
        let seen = Arc::new(Mutex::new(String::new()));
        let keep = Arc::clone(&seen);
        let previous: Arc<dyn Fn(&std::panic::PanicHookInfo<'_>) + Send + Sync> =
            Arc::from(std::panic::take_hook());
        let chain = Arc::clone(&previous);
        std::panic::set_hook(Box::new(move |info| {
            if std::thread::current().name() == Some("probe") {
                *keep.lock().unwrap() = describe(info);
            } else {
                chain(info);
            }
        }));
        let _ = std::thread::Builder::new()
            .name("probe".into())
            .spawn(f)
            .unwrap()
            .join();
        std::panic::set_hook(Box::new(move |info| previous(info)));
        seen.lock().unwrap().clone()
    }

    /// `install` writes the line to the activity log (the test build's
    /// redirected one) and still calls the hook that was there before.
    #[test]
    fn install_logs_the_panic_and_hands_over_to_the_previous_hook() {
        let _guard = HOOK_GUARD.lock().unwrap_or_else(|e| e.into_inner());
        let original = std::panic::take_hook();
        let handed_over = Arc::new(Mutex::new(false));
        let mark = Arc::clone(&handed_over);
        std::panic::set_hook(Box::new(move |_| *mark.lock().unwrap() = true));
        install();
        let _ = std::thread::Builder::new()
            .name("probe".into())
            .spawn(|| panic!("install probe 4d2"))
            .unwrap()
            .join();
        std::panic::set_hook(original);
        assert!(*handed_over.lock().unwrap());
        let log = std::fs::read_to_string(native::activity_log_path()).unwrap_or_default();
        assert!(
            log.contains("PANIC: install probe 4d2 at "),
            "not in the activity log"
        );
    }

    /// One test: the panic hook is process-wide, so two tests swapping it in
    /// parallel would read each other's panics.
    #[test]
    fn a_panic_names_its_message_location_and_thread() {
        let line = described(|| panic!("index {} out of range", 7));
        assert!(line.contains("PANIC: index 7 out of range at "), "{line}");
        assert!(line.contains("panic_log.rs:"), "{line}");
        assert!(line.ends_with("(thread probe)"), "{line}");

        let line = described(|| panic!("plain"));
        assert!(line.contains("PANIC: plain at "), "{line}");
    }
}
