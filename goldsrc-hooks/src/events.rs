//! Game -> Studio events over a named pipe (issue #434, step 1).
//!
//! ## Why
//!
//! Studio learns what a capture batch is doing from `[dod-studio]` markers the
//! patched demo `echo`es: `DEMO_START`, `NEXT_CLIP`, `START_RECORD`,
//! `BATCH_COMPLETE` and the rest. Until now they reached Studio only through
//! `qconsole.log`, which needs `-condebug`, a writable game folder, a file
//! nothing else holds open, and polling -- and the batch's end was a folder
//! HLAE creates that Studio watched for.
//!
//! ## How
//!
//! The engine's `echo` command is wrapped through its command-list node
//! ([`crate::cmd_list`], no per-build address), so every `echo` -- typed, from
//! a `.cfg`, or read from a demo's own `ConsoleCommand` frames -- passes through
//! [`wrapped_echo`] before the engine prints it. A line carrying the
//! `[dod-studio]` tag is copied to a queue; everything else is left alone.
//!
//! A background thread serves an outbound named pipe,
//! `\\.\pipe\dodstudio-hl-<pid>-events` ([`events_pipe_name`]), and writes
//! the queue to it one line at a time. Lines queued before Studio connects
//! are kept and sent on connect, and a line that fails to write is sent again
//! after the next connect, so a slow or reconnecting Studio misses nothing.
//! The exception is a problem (`GAME_PROBLEM`, #1602): it is dropped when its
//! reader goes, since the next reader's batch has nothing to do with it.
//! While nothing is being written the thread checks every half second whether
//! the reader has gone, and lets it go, so the next reader (the next batch's,
//! in a game left open, #725) connects at once.
//! The queue is capped ([`MAX_PENDING`]); past that, new lines are dropped
//! rather than growing without bound in a game nobody is listening to.
//!
//! On each connect the first line is a hello ([`HELLO`]), which carries no
//! tag, so a marker parser ignores it and a logger can note it.
//!
//! Same access rules as the inbound pipe (`remote.rs`): no remote clients,
//! the default security descriptor, and one instance kept for the game's
//! life, never shared with a pipe something else made first (#2265). On by
//! default;
//! `GOLDSRC_HOOKS_EVENTS=0` turns it off.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};

use crate::cmd_list::{self, call_real, wrap};

/// Whether to serve the pipe at all -- `GOLDSRC_HOOKS_EVENTS=0` turns it off.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// What the pipeline puts in front of every marker it echoes (Studio's
/// `native::obs::log_tail::LOG_TAG`).
pub(crate) const TAG: &str = "[dod-studio]";

/// The first line on every connection. Untagged, so it is never a marker.
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only the 32-bit pipe sends it")
)]
pub const HELLO: &str = "dodstudio-hooks events 1";

/// Lines queued and not yet written. A batch echoes a few per clip plus a
/// breadcrumb every 5000 frames, so this is days of markers.
const MAX_PENDING: usize = 4096;

static PENDING: AtomicUsize = AtomicUsize::new(0);
static SENDER: OnceLock<Sender<String>> = OnceLock::new();

/// The engine's own `echo` handler.
static REAL_ECHO: AtomicUsize = AtomicUsize::new(0);
static WRAPPED: AtomicBool = AtomicBool::new(false);
/// Set when the pipe is not served this session: its create was refused
/// (another program made the name first, #2265) or its thread did not start.
/// `echo` may still be wrapped, but no reader can ever connect.
static UNSERVED: AtomicBool = AtomicBool::new(false);
/// How many more frames `poll` retries a wrap that found nothing.
static RETRIES_LEFT: AtomicU32 = AtomicU32::new(300);

/// Where Studio finds this game's events: named after the process, beside the
/// inbound `\\.\pipe\dodstudio-hl-<pid>`.
#[cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "only the 32-bit pipe calls it")
)]
pub fn events_pipe_name(pid: u32) -> String {
    format!(r"\\.\pipe\dodstudio-hl-{pid}-events")
}

/// The line an `echo` prints, if it is one of the pipeline's markers.
fn marker_line(args: &[String]) -> Option<String> {
    let line = args.join(" ");
    let line = line.trim();
    (line.contains(TAG) && !line.contains(['\n', '\r'])).then(|| line.to_string())
}

/// Queues `line` for Studio. Never blocks, and drops the line past
/// [`MAX_PENDING`].
fn emit(line: String) {
    let Some(sender) = SENDER.get() else {
        return;
    };
    if PENDING.fetch_add(1, Ordering::AcqRel) >= MAX_PENDING {
        PENDING.fetch_sub(1, Ordering::AcqRel);
        return;
    }
    if sender.send(line).is_err() {
        PENDING.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Queues one of the hook's own markers (`label`, without the tag) for
/// Studio: the review mode's answers (#623). A label holding a line break is
/// dropped, as an `echo` of one would be.
pub(crate) fn send(label: &str) {
    if let Some(line) = wire_line(label) {
        emit(line);
    }
}

/// The line [`send`] puts on the pipe for `label`, trimmed at both ends as
/// an `echo`'s is.
pub(crate) fn wire_line(label: &str) -> Option<String> {
    marker_line(&[TAG.to_string(), label.to_string()])
}

unsafe extern "C" fn wrapped_echo() {
    if let Some(line) = marker_line(&cmd_list::args()) {
        crate::batch_end::on_marker(&line);
        crate::schedule::note_marker(&line);
        // After the marker itself, so the clip's summary follows its
        // STOP_RECORD on the pipe.
        emit(line.clone());
        crate::clip_log::on_marker(&line);
    }
    unsafe { call_real(&REAL_ECHO) };
}

/// Starts the pipe thread and wraps `echo`. Called once engfuncs are
/// captured; only the first call does anything.
pub fn install() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    if !ENABLED.load(Ordering::Relaxed) {
        RETRIES_LEFT.store(0, Ordering::Relaxed);
        unsafe {
            crate::debug::report(
                "events: off (GOLDSRC_HOOKS_EVENTS=0) -- Studio reads markers from qconsole.log (#434)",
            )
        };
        return;
    }
    let (sender, receiver) = channel::<String>();
    if SENDER.set(sender).is_err() {
        return;
    }
    #[cfg(target_arch = "x86")]
    if let Err(e) = crate::threads::spawn("ds_events_pipe", move || server::serve(receiver)) {
        UNSERVED.store(true, Ordering::Relaxed);
        unsafe {
            crate::debug::report(&format!(
                "events: the pipe thread did not start ({e}); Studio reads qconsole.log instead"
            ))
        };
    }
    #[cfg(not(target_arch = "x86"))]
    drop(receiver);
    if try_wrap() {
        RETRIES_LEFT.store(0, Ordering::Relaxed);
    }
}

/// Retries a wrap that has not found `echo` yet, for a few seconds of frames.
pub fn poll() {
    if RETRIES_LEFT.load(Ordering::Relaxed) == 0 {
        return;
    }
    if try_wrap() {
        RETRIES_LEFT.store(0, Ordering::Relaxed);
    } else if RETRIES_LEFT.fetch_sub(1, Ordering::Relaxed) == 1 {
        unsafe {
            crate::debug::report(
                "events: no echo command in the engine's command list -- Studio falls back to qconsole.log",
            )
        };
    }
}

fn try_wrap() -> bool {
    if WRAPPED.load(Ordering::Relaxed) {
        return true;
    }
    let mut found = false;
    cmd_list::for_each(|name, entry| {
        if name.eq_ignore_ascii_case(b"echo") {
            found |= wrap(entry, &REAL_ECHO, wrapped_echo);
        }
    });
    if found {
        WRAPPED.store(true, Ordering::Relaxed);
        unsafe {
            crate::debug::report(
                "events: wrapped echo; markers go to Studio over the events pipe (#434)",
            )
        };
    }
    found
}

/// Whether Studio is reading the events pipe, as far as the pipe knows: a
/// reader that has gone is noticed at the next failed write, or within half a
/// second while nothing is being written.
pub fn studio_connected() -> bool {
    server::CONNECTED.load(Ordering::Relaxed)
}

/// Whether the hook sees the pipeline's markers: `echo` is wrapped. It isn't
/// with `GOLDSRC_HOOKS_EVENTS=0`, or when the engine's list has no `echo`.
pub(crate) fn markers_seen() -> bool {
    WRAPPED.load(Ordering::Relaxed)
}

/// Whether markers go to Studio over the events pipe at all (`echo` is
/// wrapped and the pipe is served), so [`studio_connected`] means something.
/// When it isn't, Studio reads `qconsole.log` and nothing here can tell
/// whether it is there: what waits on a reader acts as with the pipe off
/// (#2265).
pub fn pipe_in_use() -> bool {
    WRAPPED.load(Ordering::Relaxed) && !UNSERVED.load(Ordering::Relaxed)
}

/// One `ds_debug_status` line.
pub fn status_line() -> Option<String> {
    WRAPPED.load(Ordering::Relaxed).then(|| {
        format!(
            "events pipe: {}, {} line(s) waiting",
            if server::CONNECTED.load(Ordering::Relaxed) {
                "Studio connected"
            } else {
                "no reader"
            },
            PENDING.load(Ordering::Relaxed)
        )
    })
}

mod server {
    use std::sync::atomic::AtomicBool;

    /// Whether a reader is connected right now.
    pub static CONNECTED: AtomicBool = AtomicBool::new(false);

    #[cfg(target_arch = "x86")]
    pub(super) use imp::serve;
    #[cfg(all(test, target_arch = "x86"))]
    pub(super) use imp::{keep_markers, make_pipe};

    #[cfg(target_arch = "x86")]
    mod imp {
        use std::collections::VecDeque;
        use std::sync::atomic::Ordering;
        use std::sync::mpsc::{Receiver, RecvTimeoutError};
        use std::time::Duration;

        use windows_sys::Win32::Foundation::{
            ERROR_NO_DATA, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
        };
        use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_OUTBOUND, WriteFile};
        use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, DisconnectNamedPipe};
        use windows_sys::Win32::System::Threading::GetCurrentProcessId;

        use super::super::{HELLO, PENDING, UNSERVED, events_pipe_name};
        use super::CONNECTED;

        fn write_line(pipe: HANDLE, line: &str) -> bool {
            let bytes = format!("{line}\n");
            let mut written = 0u32;
            // Safety: writing a local buffer to our own handle.
            let ok = unsafe {
                WriteFile(
                    pipe,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                    &mut written,
                    std::ptr::null_mut(),
                )
            };
            ok != 0 && written as usize == bytes.len()
        }

        /// Whether the connected reader has closed its end. A connect on a
        /// connected instance returns at once: `ERROR_PIPE_CONNECTED` while
        /// the reader is there, `ERROR_NO_DATA` once it has gone (measured;
        /// `PeekNamedPipe` is refused on this outbound end). A batch's reader
        /// stops when its batch ends, and in a game left open for the next
        /// batch (#725) nothing may be written for minutes: without this, the
        /// next batch's reader waited for the pipe until its first marker.
        fn reader_gone(pipe: HANDLE) -> bool {
            // Safety: our own handle, connected, so this never blocks.
            unsafe {
                ConnectNamedPipe(pipe, std::ptr::null_mut()) == 0 && GetLastError() == ERROR_NO_DATA
            }
        }

        /// The pipe's one instance, with the default security descriptor,
        /// or `INVALID_HANDLE_VALUE`, also when anything else made the name
        /// first: then nothing is served rather than shared
        /// ([`crate::pipe_server::make_one_instance`]).
        pub fn make_pipe(name: &str) -> HANDLE {
            crate::pipe_server::make_one_instance(&crate::pipe_server::OneInstance {
                name,
                access: PIPE_ACCESS_OUTBOUND,
                out_buffer_bytes: 64 * 1024,
                in_buffer_bytes: 0,
                security: None,
            })
        }

        /// Once a reader has gone: `queued`, sent as if to it, joins what
        /// waits in `retry` for the next, all but the problems, which that
        /// one's batch has nothing to do with (#1602). How many were dropped.
        pub fn keep_markers(
            retry: &mut VecDeque<String>,
            queued: impl Iterator<Item = String>,
        ) -> usize {
            retry.extend(queued);
            let all = retry.len();
            retry.retain(|line| !crate::notice::is_problem_line(line));
            all - retry.len()
        }

        /// One reader at a time: accept, write the backlog and then every
        /// new line until a write fails or the reader is seen gone, repeat,
        /// on one pipe instance that stays for the game's life. Closing it
        /// between readers would leave the name free for another process to
        /// make, and the hook's next create would fail (#2265).
        pub fn serve(receiver: Receiver<String>) {
            let name = events_pipe_name(unsafe { GetCurrentProcessId() });
            unsafe { crate::debug::report(&format!("events: serving {name} (#434)")) };
            let pipe = make_pipe(&name);
            if pipe == INVALID_HANDLE_VALUE {
                UNSERVED.store(true, Ordering::Relaxed);
                unsafe {
                    crate::debug::report(&format!(
                        "events: {}; Studio reads qconsole.log instead",
                        crate::pipe_server::not_made_line(&name, GetLastError())
                    ))
                };
                return;
            }
            // A line taken off the channel but not yet written.
            let mut retry: VecDeque<String> = VecDeque::new();
            loop {
                // Safety: our own handle; blocks until a reader opens the pipe.
                let connected = unsafe {
                    ConnectNamedPipe(pipe, std::ptr::null_mut()) != 0
                        || GetLastError() == ERROR_PIPE_CONNECTED
                };
                if connected && write_line(pipe, HELLO) {
                    CONNECTED.store(true, Ordering::Relaxed);
                    unsafe { crate::debug::report("events: Studio connected") };
                    loop {
                        let line = match retry.pop_front() {
                            Some(line) => line,
                            None => match receiver.recv_timeout(Duration::from_millis(500)) {
                                Ok(line) => line,
                                // Nothing to send, so nothing held back: a
                                // gone reader is let go and the pipe listens
                                // again for the next one.
                                Err(RecvTimeoutError::Timeout) if reader_gone(pipe) => break,
                                Err(RecvTimeoutError::Timeout) => continue,
                                Err(RecvTimeoutError::Disconnected) => break,
                            },
                        };
                        if !write_line(pipe, &line) {
                            retry.push_front(line);
                            break;
                        }
                        PENDING.fetch_sub(1, Ordering::AcqRel);
                        if crate::batch_end::is_batch_complete(&line) {
                            crate::batch_end::studio_saw_end();
                        }
                    }
                    CONNECTED.store(false, Ordering::Relaxed);
                    let dropped = keep_markers(&mut retry, receiver.try_iter());
                    PENDING.fetch_sub(dropped, Ordering::AcqRel);
                    unsafe { crate::debug::report("events: Studio disconnected") };
                }
                // Safety: our own handle; frees the instance for the next
                // reader.
                unsafe { DisconnectNamedPipe(pipe) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    /// Studio builds the same name (`native::sys::game_remote::events_pipe_name`).
    #[test]
    fn the_events_pipe_is_named_after_the_process() {
        assert_eq!(events_pipe_name(4242), r"\\.\pipe\dodstudio-hl-4242-events");
    }

    #[test]
    fn only_tagged_echoes_are_markers() {
        assert_eq!(
            marker_line(&args("[dod-studio] START_RECORD - Tick 41450")),
            Some("[dod-studio] START_RECORD - Tick 41450".to_string())
        );
        assert_eq!(
            marker_line(&args("[dod-studio] DEMO_START 5 14 2")),
            Some("[dod-studio] DEMO_START 5 14 2".to_string())
        );
        assert_eq!(marker_line(&args("hello there")), None);
        assert_eq!(marker_line(&[]), None);
    }

    /// The real pipe, end to end: lines queued before a reader connects are
    /// kept, and arrive after the hello, in order; and once that reader has
    /// gone, the next one gets in at once though nothing was written, then
    /// gets each new line once. One test, as the pipe is named after the
    /// process. 32-bit only, like the server.
    #[cfg(target_arch = "x86")]
    #[test]
    fn readers_get_everything_once_and_the_next_one_gets_in_at_once() {
        use std::io::BufRead;
        use std::time::{Duration, Instant};
        let (sender, receiver) = channel::<String>();
        let send = |line: &str| {
            PENDING.fetch_add(1, Ordering::AcqRel);
            sender.send(line.to_string()).unwrap();
        };
        send("[dod-studio] DEMO_START 1 1 2");
        send("[dod-studio] NEXT_CLIP 1 1 1 2");
        std::thread::spawn(move || server::serve(receiver));

        let name = events_pipe_name(std::process::id());
        let open = |within: Duration| {
            let started = Instant::now();
            loop {
                match std::fs::OpenOptions::new().read(true).open(&name) {
                    Ok(pipe) => break (pipe, started.elapsed()),
                    Err(_) if started.elapsed() < within => {
                        std::thread::sleep(Duration::from_millis(20))
                    }
                    Err(e) => panic!("could not open {name} within {within:?}: {e}"),
                }
            }
        };
        let (pipe, _) = open(Duration::from_secs(5));
        let mut lines = std::io::BufReader::new(pipe).lines();
        assert_eq!(lines.next().unwrap().unwrap(), HELLO);
        assert_eq!(
            lines.next().unwrap().unwrap(),
            "[dod-studio] DEMO_START 1 1 2"
        );
        send("[dod-studio] STOP_RECORD - Tick 900");
        assert_eq!(
            lines.next().unwrap().unwrap(),
            "[dod-studio] NEXT_CLIP 1 1 1 2"
        );
        assert_eq!(
            lines.next().unwrap().unwrap(),
            "[dod-studio] STOP_RECORD - Tick 900"
        );

        // The first batch's reader stops; the game writes nothing.
        drop(lines);
        let (pipe, waited) = open(Duration::from_secs(2));
        assert!(waited < Duration::from_millis(1500), "{waited:?}");
        let mut lines = std::io::BufReader::new(pipe).lines();
        assert_eq!(lines.next().unwrap().unwrap(), HELLO);
        assert!(studio_connected());
        send("[dod-studio] DEMO_START 1 1 1");
        assert_eq!(
            lines.next().unwrap().unwrap(),
            "[dod-studio] DEMO_START 1 1 1"
        );
        drop(lines);
        // Sent before the hook knows the reader has gone, and not kept for
        // the next one (#1602).
        send("[dod-studio] GAME_PROBLEM\tSpray a.png not used");
        let started = Instant::now();
        while studio_connected() || PENDING.load(Ordering::Acquire) != 0 {
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "never let go, or something left over"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Markers wait for the next reader in order; a problem doesn't.
    #[cfg(target_arch = "x86")]
    #[test]
    fn a_problem_is_not_kept_for_the_next_reader() {
        let line = |text: &str| wire_line(text).unwrap();
        let mut retry = std::collections::VecDeque::from([
            line("GAME_PROBLEM\ta"),
            line("STOP_RECORD - Tick 9"),
        ]);
        let queued = [line("GAME_PROBLEM\tb"), line("BATCH_COMPLETE")];
        assert_eq!(server::keep_markers(&mut retry, queued.into_iter()), 2);
        assert_eq!(
            retry,
            [line("STOP_RECORD - Tick 9"), line("BATCH_COMPLETE")]
        );
    }

    /// A name something else made first is not shared (#2265). The
    /// squatter leaves room for more instances, so only our create's flag
    /// refuses it. 32-bit only, like the server.
    #[cfg(target_arch = "x86")]
    #[test]
    fn a_pipe_name_already_taken_is_not_served() {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_OUTBOUND;
        let name = format!("{}-taken-test", events_pipe_name(std::process::id()));
        let squatter =
            crate::pipe_squatter::take(&name, PIPE_ACCESS_OUTBOUND).expect("the name is free");
        assert_eq!(server::make_pipe(&name), INVALID_HANDLE_VALUE);
        drop(squatter);
        // The control: with the name free, ours is made.
        let ours = server::make_pipe(&name);
        assert_ne!(ours, INVALID_HANDLE_VALUE);
        // Safety: the test's own handle, done with.
        unsafe { CloseHandle(ours) };
    }

    /// Readers come and go while another process tries all along to make
    /// the pipe's name (#2265): the name is never free for it, and every
    /// reader still gets its lines. The squatter ends at least one try in
    /// each reader's turn, between one reader going (and the next line being
    /// sent) and the next opening the pipe, around the time the server's
    /// write fails and it frees its instance; it tries all along, so it also
    /// tries while the instance is free if scheduling lets it. In a process
    /// of its own, where the real name and this module's counters are its
    /// alone. 32-bit only, like the server.
    #[cfg(target_arch = "x86")]
    #[test]
    fn the_name_stays_held_between_readers() {
        crate::own_process::in_own_process(
            "events::tests::the_name_stays_held_between_readers",
            readers_come_and_go_while_a_squatter_tries,
        );
    }

    #[cfg(target_arch = "x86")]
    fn readers_come_and_go_while_a_squatter_tries() {
        use std::io::BufRead;
        use std::time::{Duration, Instant};
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_OUTBOUND;
        const READERS: usize = 200;
        let (sender, receiver) = channel::<String>();
        let send = |line: &str| {
            PENDING.fetch_add(1, Ordering::AcqRel);
            sender.send(line.to_string()).unwrap();
        };
        std::thread::spawn(move || server::serve(receiver));
        let name = events_pipe_name(std::process::id());
        let open = || {
            let started = Instant::now();
            loop {
                match std::fs::OpenOptions::new().read(true).open(&name) {
                    Ok(pipe) => break std::io::BufReader::new(pipe).lines(),
                    Err(_) if started.elapsed() < Duration::from_secs(5) => {
                        std::thread::sleep(Duration::from_millis(1))
                    }
                    Err(e) => panic!("could not open {name} within 5 s: {e}"),
                }
            }
        };
        let mut lines = open();
        assert_eq!(lines.next().and_then(Result::ok).as_deref(), Some(HELLO));
        drop(lines);
        let squatter = crate::pipe_squatter::Spinner::start(&name, PIPE_ACCESS_OUTBOUND);
        for reader in 1..=READERS {
            // Sent after the last reader left: its write fails, so the server
            // lets that reader go and keeps the line for this one.
            let line = format!("[dod-studio] NEXT_CLIP {reader} 1 1 2");
            send(&line);
            // A try in this turn, around the time the server's write fails
            // and it frees the instance.
            squatter.wait_for_a_try();
            let mut lines = open();
            for expected in [HELLO, line.as_str()] {
                assert_eq!(
                    lines.next().and_then(Result::ok).as_deref(),
                    Some(expected),
                    "reader {reader}; the squatter made the name: {}",
                    squatter.got_in()
                );
            }
        }
        match squatter.stop() {
            // A guard on the counter: a squatter that stops trying fails in
            // `wait_for_a_try` above, so this holds whenever it is reached.
            Ok(tries) => assert!(
                tries > READERS as u64,
                "only {tries} tries for {READERS} turns: the waits above should have stopped this"
            ),
            Err(tries) => panic!("the squatter made the name between readers ({tries} tries)"),
        }
    }

    /// A name another program made first leaves the pipe unserved, and the
    /// pipe is then not in use though `echo` is wrapped, so the OBS wait, a
    /// held batch's "Studio is gone" and the quit after a batch act as with
    /// the pipe off instead of waiting on a reader that can never connect
    /// (#2265). In a process of its own, where the real name and this
    /// module's flags are its alone. 32-bit only, like the server.
    #[cfg(target_arch = "x86")]
    #[test]
    fn a_taken_name_leaves_the_pipe_not_in_use() {
        crate::own_process::in_own_process(
            "events::tests::a_taken_name_leaves_the_pipe_not_in_use",
            serve_with_the_name_taken,
        );
    }

    #[cfg(target_arch = "x86")]
    fn serve_with_the_name_taken() {
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_OUTBOUND;
        let name = events_pipe_name(std::process::id());
        let _squatter =
            crate::pipe_squatter::take(&name, PIPE_ACCESS_OUTBOUND).expect("the name is free");
        let (_sender, receiver) = channel::<String>();
        // Returns at once: the create is refused.
        server::serve(receiver);
        // As the wrap would.
        WRAPPED.store(true, Ordering::Relaxed);
        assert!(!pipe_in_use());
    }

    #[test]
    fn the_hello_is_never_a_marker() {
        assert!(!HELLO.contains(TAG));
    }
}
