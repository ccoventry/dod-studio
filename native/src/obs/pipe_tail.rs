//! Reading the pipeline's markers from the game's events pipe (#434, step 1).
//!
//! The hook DLL (`goldsrc-hooks/src/events.rs`) forwards every `[dod-studio]`
//! `echo` to `\\.\pipe\dodstudio-hl-<pid>-events` as the engine runs it. That
//! is the same line `qconsole.log` would get, without `-condebug`, the file,
//! or polling it. This reader finds the running `hl.exe`, connects, and turns
//! each line into a [`Marker`] with `via_pipe` set.
//!
//! [`MarkerGate`] decides which source feeds the capture loop: the log until
//! this connects, the pipe after. A game without the hook (or with
//! `GOLDSRC_HOOKS_EVENTS=0`) never serves the pipe, so the log simply stays
//! the source, exactly as before.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use super::log_tail::{Marker, parse_marker};
use super::marker_gate::{AlreadyDelivered, MarkerGate};

/// How often to look for the game and its pipe before the first connection.
const RETRY: Duration = Duration::from_millis(250);

/// Connects to the game's events pipe and forwards its markers.
pub struct PipeTailer {
    /// Called once per connection, with the game's pid and its hello line.
    on_connect: Box<dyn Fn(u32, &str) + Send>,
}

impl PipeTailer {
    pub fn new(on_connect: impl Fn(u32, &str) + Send + 'static) -> Self {
        Self {
            on_connect: Box::new(on_connect),
        }
    }

    /// Runs until `cancel` is raised or the receiver hangs up. While
    /// connected it waits for the game's next line, the game closing its end
    /// (it exits, or the batch kills it), or `cancel`, and lets go of the
    /// pipe on any of them.
    pub fn run(self, tx: Sender<Marker>, cancel: Arc<AtomicBool>, gate: Arc<MarkerGate>) {
        let mut refused = HashSet::new();
        while !cancel.load(Ordering::Relaxed) {
            let Some((pid, pipe)) = open_any_game(&mut refused) else {
                std::thread::sleep(RETRY);
                continue;
            };
            let skip = gate.switch_to_pipe();
            let pipe = UntilCancelled {
                pipe,
                cancel: Arc::clone(&cancel),
            };
            // Lossy, like the log: a mangled byte must never stop the stream.
            let mut lines = BufReader::new(pipe)
                .split(b'\n')
                .map_while(Result::ok)
                .map(|bytes| {
                    String::from_utf8_lossy(&bytes)
                        .trim_end_matches('\r')
                        .to_string()
                });
            match lines.next() {
                Some(hello) => (self.on_connect)(pid, &hello),
                None => continue,
            }
            if !forward(lines, skip, &tx, crate::review_queue::hand_on) {
                return;
            }
        }
    }
}

/// How often a connected reader looks for new bytes and for `cancel`. Short:
/// OBS mode starts and stops recording on these markers.
const POLL: Duration = Duration::from_millis(5);

/// The events pipe, read so that `cancel` ends the read rather than a line
/// that may never come. A batch run in a game that stays open (#725) ends
/// with the game still serving the pipe, which takes one reader at a time
/// and lets one go only once its handle is closed: a reader left waiting in
/// a read would hold the pipe until the next batch's first marker, take that
/// marker and drop it, and keep the next batch's reader out until then.
struct UntilCancelled {
    pipe: std::fs::File,
    cancel: Arc<AtomicBool>,
}

impl Read for UntilCancelled {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if self.cancel.load(Ordering::Relaxed) {
                return Ok(0);
            }
            match bytes_waiting(&self.pipe) {
                Some(0) => std::thread::sleep(POLL),
                // Bytes waiting, so the read returns at once; or the pipe is
                // broken, and the read says how.
                _ => return self.pipe.read(buf),
            }
        }
    }
}

/// Bytes waiting in `pipe`, or `None` when it can't say (the game closed its
/// end, or this isn't a pipe).
#[cfg(windows)]
fn bytes_waiting(pipe: &std::fs::File) -> Option<u32> {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn PeekNamedPipe(
            pipe: *mut std::ffi::c_void,
            buffer: *mut std::ffi::c_void,
            buffer_size: u32,
            bytes_read: *mut u32,
            total_available: *mut u32,
            left_this_message: *mut u32,
        ) -> i32;
    }
    let mut available = 0u32;
    // SAFETY: the handle `pipe` owns; with no buffer only the count is written.
    let ok = unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut available,
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(available)
}

/// No named pipes to peek at: the read blocks as a plain one does.
#[cfg(not(windows))]
fn bytes_waiting(_pipe: &std::fs::File) -> Option<u32> {
    None
}

/// Sends every marker in `lines` but the ones the log already delivered
/// (an open game's early-lines echo goes anyway), marked as from the pipe. A
/// line `of_review` takes goes no further: an answer a review left waiting.
/// False when the receiver has hung up.
fn forward(
    lines: impl Iterator<Item = String>,
    mut skip: AlreadyDelivered,
    tx: &Sender<Marker>,
    of_review: impl Fn(&str) -> bool,
) -> bool {
    for line in lines {
        if of_review(&line) {
            continue;
        }
        let Some(mut marker) = parse_marker(&line) else {
            continue;
        };
        // An open game's early-lines echo goes on even when the log brought
        // it: the capture loop needs the pipe's own copy to know where the
        // pipe's lines from this batch start, since a backlog an earlier
        // batch left comes before it (#725). A repeat of it does nothing.
        if skip.seen(&marker.label) && !crate::game_handoff::is_early_lines_echo(&marker.label) {
            continue;
        }
        marker.via_pipe = true;
        if tx.send(marker).is_err() {
            return false;
        }
    }
    true
}

/// The first running `hl.exe` whose events pipe opens and is served by that
/// game (#1959). `refused` holds the games whose pipe another process serves,
/// so each is logged once rather than at every retry.
fn open_any_game(refused: &mut HashSet<u32>) -> Option<(u32, std::fs::File)> {
    use crate::sys::game_remote::{EventsNotOpened, events_pipe_name, open_events_pipe};
    crate::sys::process::game_pids()
        .into_iter()
        .find_map(|pid| match open_events_pipe(pid) {
            Ok(pipe) => Some((pid, pipe)),
            Err(EventsNotOpened::NotTheGame(why)) => {
                if refused.insert(pid) {
                    crate::log_markdown(&why.line(&events_pipe_name(pid), pid));
                }
                None
            }
            Err(EventsNotOpened::Open(_)) => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::obs::MarkerKind;

    fn lines(text: &str) -> impl Iterator<Item = String> + '_ {
        text.lines().map(str::to_string)
    }

    #[test]
    fn markers_are_forwarded_and_marked_as_from_the_pipe() {
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(forward(
            lines("[dod-studio] DEMO_START 1 2 3\nnoise\n[dod-studio] BATCH_COMPLETE"),
            AlreadyDelivered::default(),
            &tx,
            |_| false
        ));
        let got: Vec<Marker> = rx.try_iter().collect();
        assert_eq!(got.len(), 2);
        assert!(got.iter().all(|m| m.via_pipe));
        assert_eq!(got[0].kind, MarkerKind::DemoStart);
        assert_eq!(got[0].demo_progress, Some((1, 2, 3)));
        assert_eq!(got[1].kind, MarkerKind::BatchComplete);
    }

    /// Answers given while Studio was closed: a batch or a watch that read the
    /// pipe next threw them away.
    #[test]
    fn a_reviews_lines_go_to_the_review_and_not_to_the_batch() {
        let (tx, rx) = std::sync::mpsc::channel();
        let answers = std::cell::RefCell::new(Vec::new());
        forward(
            lines("[dod-studio] REVIEW\ta.dem\ta#1\tyes\t1\t2\n[dod-studio] DEMO_START 1 1 2"),
            AlreadyDelivered::default(),
            &tx,
            |line| {
                let of_review = crate::review_queue::parse_event(line).is_some();
                if of_review {
                    answers.borrow_mut().push(line.to_string());
                }
                of_review
            },
        );
        assert_eq!(answers.borrow().len(), 1);
        assert_eq!(rx.try_iter().count(), 1);
    }

    #[test]
    fn markers_the_log_already_delivered_are_skipped() {
        // The log sent the first two before the pipe connected; the pipe's
        // replay starts from the game's first marker.
        let gate = MarkerGate::default();
        assert!(gate.admit_from_log("DEMO_START 1 1 2"));
        assert!(gate.admit_from_log("NEXT_CLIP 1 1 1 2"));
        let skip = gate.switch_to_pipe();

        let (tx, rx) = std::sync::mpsc::channel();
        forward(
            lines(
                "[dod-studio] DEMO_START 1 1 2\n[dod-studio] NEXT_CLIP 1 1 1 2\n[dod-studio] AUDIO_SYNC - Tick 900",
            ),
            skip,
            &tx,
            |_| false,
        );
        let got: Vec<Marker> = rx.try_iter().collect();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].kind, MarkerKind::AudioSync);
    }

    /// #1358: a hook-only line between two console markers goes on, and the
    /// `START_RECORD` the log already sent doesn't go on a second time.
    #[test]
    fn a_hook_only_line_in_the_replay_goes_on_and_nothing_repeats() {
        let gate = MarkerGate::default();
        for label in [
            "DEMO_START 1 1 2",
            "NEXT_CLIP 1 1 1 2",
            "START_RECORD - Tick 900",
        ] {
            assert!(gate.admit_from_log(label));
        }
        let skip = gate.switch_to_pipe();

        let (tx, rx) = std::sync::mpsc::channel();
        forward(
            lines(concat!(
                "[dod-studio] DEMO_START 1 1 2\n",
                "[dod-studio] NEXT_CLIP 1 1 1 2\n",
                "[dod-studio] KILLFEED_LAYOUT\teven\n",
                "[dod-studio] START_RECORD - Tick 900\n",
                "[dod-studio] STOP_RECORD - Tick 1200",
            )),
            skip,
            &tx,
            |_| false,
        );
        let got: Vec<String> = rx.try_iter().map(|m| m.label).collect();
        assert_eq!(got, ["KILLFEED_LAYOUT\teven", "STOP_RECORD - Tick 1200"]);
    }

    /// #725: an open game's backlog from an earlier batch comes before the
    /// echo, and the echo goes on though the log brought it first, so the
    /// capture loop can tell the two apart.
    #[test]
    fn the_echo_goes_on_though_the_log_brought_it() {
        let gate = MarkerGate::default();
        for label in ["RAN_EARLY_LINES 1-0", "DEMO_START 1 1 3"] {
            assert!(gate.admit_from_log(label));
        }
        let skip = gate.switch_to_pipe();

        let (tx, rx) = std::sync::mpsc::channel();
        forward(
            lines(concat!(
                "[dod-studio] CLIP_SUMMARY\tclip=2\tmarkers=START_RECORD\n",
                "[dod-studio] RAN_EARLY_LINES 1-0\n",
                "[dod-studio] DEMO_START 1 1 3\n",
                "[dod-studio] NEXT_CLIP 1 1 1 3",
            )),
            skip,
            &tx,
            |_| false,
        );
        let got: Vec<String> = rx.try_iter().map(|m| m.label).collect();
        assert_eq!(
            got,
            [
                "CLIP_SUMMARY\tclip=2\tmarkers=START_RECORD",
                "RAN_EARLY_LINES 1-0",
                "NEXT_CLIP 1 1 1 3"
            ]
        );
    }

    /// #725: a cancelled reader lets go of the pipe at once, so the game's
    /// next write fails and is kept for the next reader, instead of the old
    /// reader taking it.
    #[cfg(windows)]
    #[test]
    fn a_cancelled_reader_lets_go_of_the_pipe() {
        use std::io::Write;
        use std::os::windows::io::FromRawHandle;

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CreateNamedPipeW(
                name: *const u16,
                open_mode: u32,
                pipe_mode: u32,
                max_instances: u32,
                out_buffer: u32,
                in_buffer: u32,
                default_timeout: u32,
                security: *mut std::ffi::c_void,
            ) -> *mut std::ffi::c_void;
            fn ConnectNamedPipe(
                pipe: *mut std::ffi::c_void,
                overlapped: *mut std::ffi::c_void,
            ) -> i32;
        }
        const PIPE_ACCESS_OUTBOUND: u32 = 0x2;
        let name = format!(r"\\.\pipe\dodstudio-pipe-tail-test-{}", std::process::id());
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: a NUL-terminated name, byte mode, no security attributes.
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_OUTBOUND,
                0,
                1,
                4096,
                0,
                0,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(handle as isize, -1, "could not create {name}");
        let handle = handle as usize;
        let (wrote_tx, wrote_rx) = std::sync::mpsc::channel();
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            let handle = handle as *mut std::ffi::c_void;
            // SAFETY: the handle just created; blocks until the client opens it.
            unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) };
            // SAFETY: an owned pipe handle; the File closes it.
            let mut pipe = unsafe { std::fs::File::from_raw_handle(handle) };
            pipe.write_all(b"hello\n").unwrap();
            go_rx.recv().unwrap();
            wrote_tx.send(pipe.write_all(b"next\n").is_ok()).unwrap();
        });

        let mut client = None;
        // The server thread may not be listening yet on a loaded machine.
        let open_deadline = std::time::Instant::now() + Duration::from_secs(30);
        while std::time::Instant::now() < open_deadline {
            match std::fs::OpenOptions::new().read(true).open(&name) {
                Ok(pipe) => {
                    client = Some(pipe);
                    break;
                }
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let reader = UntilCancelled {
            pipe: client.expect("the test pipe never opened"),
            cancel: Arc::clone(&cancel),
        };
        let (read_tx, read_rx) = std::sync::mpsc::channel::<()>();
        let reading = std::thread::spawn(move || {
            let mut lines = BufReader::new(reader).lines().map_while(Result::ok);
            let hello = lines.next();
            let _ = read_tx.send(());
            // Nothing more comes: only `cancel` ends this.
            let rest: Vec<String> = lines.collect();
            (hello, rest)
        });
        // Cancel only once the first line is in, however slow the machine is.
        read_rx
            .recv_timeout(Duration::from_secs(30))
            .expect("the reader never saw the first line");
        cancel.store(true, Ordering::Relaxed);
        let (hello, rest) = reading.join().unwrap();
        assert_eq!(hello.as_deref(), Some("hello"));
        assert!(rest.is_empty(), "{rest:?}");
        // The reader is gone: the game's next line fails, so it keeps it.
        go_tx.send(()).unwrap();
        assert!(!wrote_rx.recv().unwrap());
        server.join().unwrap();
    }
}
