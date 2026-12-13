//! Every cvar's value, asked from a game DoD Studio launched (#478).
//!
//! The hook DLL (`goldsrc-hooks/src/cvar_list.rs`) serves
//! `\\.\pipe\dodstudio-hl-<pid>-cvars` in every game Studio starts, open only
//! to the user the game runs as. Opening it is one request: the game reads its
//! cvar list on its own thread at the next frame and writes a hello line, one
//! `name<TAB>flags<TAB>value` line per cvar and an `end <count>` line, then
//! closes. A password-like cvar comes with no value. Reading changes nothing
//! in the game. A game without the pipe (not started by Studio, or a hook from
//! before #478) is [`CvarAnswer::NotListening`].

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The game's cvars pipe. Must match `goldsrc-hooks`'
/// `cvar_list::cvars_pipe_name` to the character.
pub fn cvars_pipe_name(pid: u32) -> String {
    format!(r"\\.\pipe\dodstudio-hl-{pid}-cvars")
}

/// The hook's first line; must match `cvar_list::HELLO`.
const HELLO: &str = "dodstudio-hooks cvars 1";
/// The hook's answer when no frame ran in time; must match `cvar_list::BUSY`.
const BUSY: &str = "busy";
/// `cvardef.h`'s `FCVAR_PROTECTED`: the hook sets it on every cvar it sends
/// without a value (a password, or one the game protects).
const FCVAR_PROTECTED: i32 = 1 << 5;

/// One cvar as the game has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveCvar {
    pub name: String,
    pub flags: i32,
    pub value: String,
}

impl LiveCvar {
    /// A password or protected setting: the game sent no value.
    pub fn is_protected(&self) -> bool {
        self.flags & FCVAR_PROTECTED != 0
    }
}

/// What the game said.
#[derive(Debug, PartialEq, Eq)]
pub enum CvarAnswer {
    /// Every cvar, in the engine's list order.
    Values(Vec<LiveCvar>),
    /// No game with that pid serves the pipe.
    NotListening,
    /// The game ran no frame in time (a map loading); ask again.
    Busy,
}

/// Why the game's cvars could not be read. Each names the pipe.
#[derive(Debug, PartialEq, Eq)]
pub enum CvarAskError {
    /// The pipe exists but would not open.
    Open(String, String),
    /// The read failed before any byte came.
    Read(String, String),
    /// Nothing whole came within [`ANSWER_TIMEOUT`].
    TimedOut(String),
    /// The answer did not start with the hook's hello line.
    NotACvarList(String, String),
    /// The game closed the pipe before writing anything (it is closing).
    Closed(String),
    /// The answer stopped before its `end` line.
    CutShort(String, usize),
    /// The `end` line's count is not the number of cvars sent.
    WrongCount(String, String, usize),
    /// A line is not `name<TAB>flags<TAB>value` (1-based line number).
    BadLine(String, usize),
    /// The answer ran past [`MAX_ANSWER_BYTES`].
    TooLong(String),
    /// Another process serves the game's pipe name (its pid).
    WrongServer(String, u32, u32),
    /// Windows didn't say which process serves the pipe.
    UnknownServer(String),
}

impl std::fmt::Display for CvarAskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::messages::game_remote as m;
        let text = match self {
            Self::Open(name, e) => m::could_not_open_pipe(name, e),
            Self::Read(name, e) => m::could_not_read_pipe(name, e),
            Self::TimedOut(name) => m::cvar_answer_timed_out(name, ANSWER_TIMEOUT.as_secs()),
            Self::NotACvarList(name, first) => m::unexpected_cvar_answer(name, first),
            Self::Closed(name) => m::cvar_pipe_closed(name),
            Self::CutShort(name, got) => m::cvar_answer_cut_short(name, *got),
            Self::WrongCount(name, said, got) => m::cvar_answer_wrong_count(name, said, *got),
            Self::BadLine(name, line) => m::cvar_answer_bad_line(name, *line),
            Self::TooLong(name) => m::cvar_answer_too_long(name, MAX_ANSWER_BYTES),
            Self::WrongServer(name, pid, server) => m::cvar_pipe_wrong_server(name, *pid, *server),
            Self::UnknownServer(name) => m::cvar_pipe_unknown_server(name),
        };
        f.write_str(&text)
    }
}

/// A pipe not found is tried again this many times, this far apart (a game
/// still starting its hook).
const RETRIES: u32 = 8;
const RETRY_WAIT: Duration = Duration::from_millis(25);
/// The pipe serves one client at a time, so a second client gets "busy" while
/// another is answered; it keeps trying this long (two of the game's 3 s
/// waits for a frame, and a second), then reports the game busy.
const BUSY_WAIT: Duration = Duration::from_secs(7);
/// `ERROR_PIPE_BUSY`.
const ERROR_PIPE_BUSY: i32 = 231;
/// The game waits up to 3 s for a frame; this covers that and the read.
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);
/// The most read from the pipe. A game's ~600 cvars come to about 25 KB; the
/// engine caps a cvar's value at 255 bytes and the hook its list at 8192
/// cvars, which stays under this.
pub const MAX_ANSWER_BYTES: usize = 4 * 1024 * 1024;
/// How long a read left running after the timeout is given to stop.
const CANCEL_WAIT: Duration = Duration::from_millis(500);
/// Reader threads running, so a test can see none is left behind.
static READERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Asks the game running as `pid` for every cvar. Waits at most
/// [`ANSWER_TIMEOUT`]; call it off the UI thread.
pub fn read_cvars(pid: u32) -> Result<CvarAnswer, CvarAskError> {
    read_cvars_from(pid, server_pid)
}

/// [`read_cvars`], with `server_pid` saying which process serves a pipe.
fn read_cvars_from(
    pid: u32,
    server_pid: impl Fn(&std::fs::File) -> Option<u32>,
) -> Result<CvarAnswer, CvarAskError> {
    let name = cvars_pipe_name(pid);
    let pipe = match open_pipe(&name, BUSY_WAIT)? {
        Ok(pipe) => pipe,
        Err(answer) => return Ok(answer),
    };
    // Any process can make a pipe of that name first; only the game's own
    // answer is read.
    match server_pid(&pipe) {
        Some(server) if server == pid => {}
        Some(server) => return Err(CvarAskError::WrongServer(name, pid, server)),
        None => return Err(CvarAskError::UnknownServer(name)),
    }
    let bytes = read_bounded(pipe, &name, ANSWER_TIMEOUT)?;
    parse_answer(&name, &String::from_utf8_lossy(&bytes))
}

/// Opens the game's pipe, waiting out a moment's "not found" and, up to
/// `busy_wait`, another client being answered. `Ok(Err(answer))` when there is
/// nothing to read: no pipe, or still busy.
fn open_pipe(
    name: &str,
    busy_wait: Duration,
) -> Result<Result<std::fs::File, CvarAnswer>, CvarAskError> {
    let mut attempt = 0;
    let started = std::time::Instant::now();
    loop {
        // Read-only, so whoever serves the name can't act as Studio's user:
        // Windows lets a pipe's server impersonate a client only once it has
        // read something the client wrote.
        match std::fs::OpenOptions::new().read(true).open(name) {
            Ok(pipe) => return Ok(Ok(pipe)),
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && started.elapsed() < busy_wait =>
            {
                std::thread::sleep(RETRY_WAIT);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && attempt < RETRIES => {
                attempt += 1;
                std::thread::sleep(RETRY_WAIT);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Err(CvarAnswer::NotListening));
            }
            // Still answering others after `busy_wait`: a stalled game with
            // another client ahead (seen live, #478).
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                return Ok(Err(CvarAnswer::Busy));
            }
            Err(e) => return Err(CvarAskError::Open(name.to_string(), e.to_string())),
        }
    }
}

/// Reads the whole answer on a thread of its own (a pipe read can't time out
/// by itself), at most [`MAX_ANSWER_BYTES`] and [`ANSWER_TIMEOUT`]. On a
/// timeout the read is cancelled and the thread joined, so none is left
/// behind waiting on a game that never answers.
fn read_bounded(
    pipe: std::fs::File,
    name: &str,
    timeout: Duration,
) -> Result<Vec<u8>, CvarAskError> {
    let stop = Arc::new(AtomicBool::new(false));
    let (sender, receiver) = std::sync::mpsc::channel();
    let reader = {
        let stop = Arc::clone(&stop);
        READERS.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            let _ = sender.send(read_up_to(pipe, MAX_ANSWER_BYTES, &stop));
            READERS.fetch_sub(1, Ordering::SeqCst);
        })
    };
    let answer = match receiver.recv_timeout(timeout) {
        Ok(answer) => answer,
        Err(_) => {
            stop.store(true, Ordering::SeqCst);
            // The cancel can land between two reads; it is sent until the
            // thread has noticed `stop`.
            let started = std::time::Instant::now();
            while !reader.is_finished() && started.elapsed() < CANCEL_WAIT {
                cancel_read(&reader);
                std::thread::sleep(Duration::from_millis(10));
            }
            if reader.is_finished() {
                let _ = reader.join();
            }
            return Err(CvarAskError::TimedOut(name.to_string()));
        }
    };
    let _ = reader.join();
    match answer {
        ReadOutcome::Whole(bytes) => Ok(bytes),
        ReadOutcome::TooLong => Err(CvarAskError::TooLong(name.to_string())),
        ReadOutcome::Failed(e) => Err(CvarAskError::Read(name.to_string(), e)),
    }
}

/// What [`read_up_to`] got.
#[derive(Debug, PartialEq, Eq)]
enum ReadOutcome {
    Whole(Vec<u8>),
    TooLong,
    Failed(String),
}

/// Reads `source` to its end, or to `most` bytes and one more (too long), or
/// until `stop` is set.
fn read_up_to(mut source: impl std::io::Read, most: usize, stop: &AtomicBool) -> ReadOutcome {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        if stop.load(Ordering::SeqCst) {
            return ReadOutcome::Failed("cancelled".into());
        }
        match source.read(&mut chunk) {
            Ok(0) => return ReadOutcome::Whole(bytes),
            Ok(n) => {
                if bytes.len() + n > most {
                    return ReadOutcome::TooLong;
                }
                bytes.extend_from_slice(&chunk[..n]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            // A pipe the game closed ends in an error (broken pipe) rather
            // than at its end; what came before it is the answer, and the
            // parse says whether it is whole.
            Err(_) if !bytes.is_empty() => return ReadOutcome::Whole(bytes),
            Err(e) => return ReadOutcome::Failed(e.to_string()),
        }
    }
}

/// The pid of the process serving the pipe, when Windows can say.
#[cfg(windows)]
fn server_pid(pipe: &std::fs::File) -> Option<u32> {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetNamedPipeServerProcessId(pipe: *mut std::ffi::c_void, pid: *mut u32) -> i32;
    }
    let mut pid = 0u32;
    // SAFETY: `pipe` owns the handle; only `pid` is written.
    let ok = unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) };
    (ok != 0).then_some(pid)
}

#[cfg(not(windows))]
fn server_pid(_pipe: &std::fs::File) -> Option<u32> {
    None
}

/// Cancels the blocking read `reader` is in, if any.
#[cfg(windows)]
fn cancel_read(reader: &std::thread::JoinHandle<()>) {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CancelSynchronousIo(thread: *mut std::ffi::c_void) -> i32;
    }
    // SAFETY: the JoinHandle keeps the thread handle open; a thread with no
    // read pending only makes the call fail.
    unsafe { CancelSynchronousIo(reader.as_raw_handle()) };
}

#[cfg(not(windows))]
fn cancel_read(_reader: &std::thread::JoinHandle<()>) {}

/// Reads the hook's answer (see the module doc). Every line before `end` must
/// be a cvar line, and `end`'s count must be the number sent.
pub fn parse_answer(name: &str, text: &str) -> Result<CvarAnswer, CvarAskError> {
    if text.is_empty() {
        return Err(CvarAskError::Closed(name.into()));
    }
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    if first != HELLO {
        return Err(CvarAskError::NotACvarList(name.into(), first.into()));
    }
    let mut cvars = Vec::new();
    for (index, line) in lines.enumerate() {
        if line == BUSY && cvars.is_empty() {
            return Ok(CvarAnswer::Busy);
        }
        if let Some(count) = line.strip_prefix("end ") {
            if count.parse::<usize>() != Ok(cvars.len()) {
                return Err(CvarAskError::WrongCount(
                    name.into(),
                    line.into(),
                    cvars.len(),
                ));
            }
            return Ok(CvarAnswer::Values(cvars));
        }
        let mut fields = line.splitn(3, '\t');
        let (Some(cvar), Some(Ok(flags)), Some(value)) = (
            fields.next().filter(|cvar| !cvar.is_empty()),
            fields.next().map(str::parse::<i32>),
            fields.next(),
        ) else {
            // +2: line 1 is the hello.
            return Err(CvarAskError::BadLine(name.into(), index + 2));
        };
        cvars.push(LiveCvar {
            name: cvar.to_string(),
            flags,
            value: value.to_string(),
        });
    }
    Err(CvarAskError::CutShort(name.into(), cvars.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pipe_is_named_after_the_game_process() {
        // goldsrc-hooks' cvar_list.rs pins the same string.
        assert_eq!(cvars_pipe_name(4242), r"\\.\pipe\dodstudio-hl-4242-cvars");
    }

    #[test]
    fn an_answer_lists_every_cvar_until_its_end_line() {
        let text =
            "dodstudio-hooks cvars 1\nr_decals\t1\t4096\nname\t3\tm00 cat\npassword\t32\t\nend 3\n";
        let Ok(CvarAnswer::Values(cvars)) = parse_answer("p", text) else {
            panic!("not values");
        };
        assert_eq!(cvars.len(), 3);
        assert_eq!(
            cvars[1],
            LiveCvar {
                name: "name".into(),
                flags: 3,
                value: "m00 cat".into()
            }
        );
        assert!(cvars[2].is_protected());
        assert!(!cvars[0].is_protected());
    }

    #[test]
    fn a_busy_game_says_so() {
        assert_eq!(
            parse_answer("p", "dodstudio-hooks cvars 1\nbusy\n"),
            Ok(CvarAnswer::Busy)
        );
    }

    #[test]
    fn a_cut_short_or_foreign_answer_is_an_error() {
        assert_eq!(
            parse_answer("p", "dodstudio-hooks cvars 1\nr_decals\t1\t4096\n"),
            Err(CvarAskError::CutShort("p".into(), 1))
        );
        assert!(matches!(
            parse_answer("p", "hello\nend 0\n"),
            Err(CvarAskError::NotACvarList(..))
        ));
        // A game closing as it is asked sends nothing (seen live, #478).
        assert_eq!(parse_answer("p", ""), Err(CvarAskError::Closed("p".into())));
    }

    #[test]
    fn an_end_line_that_miscounts_is_an_error() {
        // A dropped line in the middle would otherwise pass as a whole list.
        assert_eq!(
            parse_answer("p", "dodstudio-hooks cvars 1\na\t0\t1\nend 2\n"),
            Err(CvarAskError::WrongCount("p".into(), "end 2".into(), 1))
        );
        assert!(parse_answer("p", "dodstudio-hooks cvars 1\nend x\n").is_err());
    }

    #[test]
    fn a_line_that_is_not_a_cvar_is_an_error() {
        for bad in ["no tabs", "a\tnot a number\tv", "\t0\tv", "a\t0"] {
            let text = format!("dodstudio-hooks cvars 1\nok\t0\t1\n{bad}\nend 2\n");
            assert_eq!(
                parse_answer("p", &text),
                Err(CvarAskError::BadLine("p".into(), 3)),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_read_stops_past_the_ceiling() {
        let stop = AtomicBool::new(false);
        let big = vec![b'a'; 100];
        assert_eq!(read_up_to(&big[..], 99, &stop), ReadOutcome::TooLong);
        assert_eq!(
            read_up_to(&big[..], 100, &stop),
            ReadOutcome::Whole(big.clone())
        );
    }

    #[test]
    fn a_stopped_read_ends() {
        let stop = AtomicBool::new(true);
        assert!(matches!(
            read_up_to(&b"abc"[..], 10, &stop),
            ReadOutcome::Failed(_)
        ));
    }

    #[test]
    fn every_error_names_the_pipe() {
        for e in [
            CvarAskError::TimedOut("PIPE".into()),
            CvarAskError::TooLong("PIPE".into()),
            CvarAskError::WrongServer("PIPE".into(), 1, 2),
            CvarAskError::UnknownServer("PIPE".into()),
            CvarAskError::BadLine("PIPE".into(), 3),
        ] {
            assert!(e.to_string().contains("PIPE"), "{e}");
        }
        assert!(
            CvarAskError::TimedOut("p".into())
                .to_string()
                .contains(&ANSWER_TIMEOUT.as_secs().to_string())
        );
    }

    #[test]
    fn a_game_with_no_pipe_is_reported_as_not_listening() {
        assert_eq!(read_cvars(u32::MAX - 7), Ok(CvarAnswer::NotListening));
    }
}

/// Real pipes: a server that never writes, and one made by the wrong process.
#[cfg(all(test, windows))]
mod pipe_tests {
    use super::*;
    use std::os::windows::io::{FromRawHandle, OwnedHandle};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateNamedPipeW(
            name: *const u16,
            open_mode: u32,
            pipe_mode: u32,
            max_instances: u32,
            out_size: u32,
            in_size: u32,
            timeout: u32,
            security: *mut std::ffi::c_void,
        ) -> *mut std::ffi::c_void;
    }

    /// A one-way byte pipe, as the hook serves.
    fn make_pipe(name: &str) -> OwnedHandle {
        const PIPE_ACCESS_OUTBOUND: u32 = 2;
        make_pipe_as(name, PIPE_ACCESS_OUTBOUND, 0)
    }

    fn make_pipe_as(name: &str, open_mode: u32, pipe_mode: u32) -> OwnedHandle {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let no_security = std::ptr::null_mut();
        // SAFETY: `wide` is a NUL-ended name; no security attributes.
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                open_mode,
                pipe_mode,
                1,
                4096,
                4096,
                0,
                no_security,
            )
        };
        assert!(!handle.is_null() && handle as isize != -1, "pipe not made");
        // SAFETY: a fresh, valid handle this test owns.
        unsafe { OwnedHandle::from_raw_handle(handle) }
    }

    #[test]
    fn a_pipe_still_answering_another_client_is_busy() {
        let name = cvars_pipe_name(std::process::id().wrapping_add(12));
        let _server = make_pipe(&name);
        // The one instance is taken by a client ahead of us.
        let _ahead = std::fs::OpenOptions::new().read(true).open(&name).unwrap();
        let started = std::time::Instant::now();
        assert!(matches!(
            open_pipe(&name, Duration::from_millis(150)),
            Ok(Err(CvarAnswer::Busy))
        ));
        assert!(started.elapsed() >= Duration::from_millis(150));
    }

    #[test]
    fn a_pipe_another_process_serves_is_not_read() {
        // This test process makes the pipe for a pid that isn't its own.
        let pid = std::process::id().wrapping_add(4);
        let _server = make_pipe(&cvars_pipe_name(pid));
        assert_eq!(
            read_cvars(pid),
            Err(CvarAskError::WrongServer(
                cvars_pipe_name(pid),
                pid,
                std::process::id()
            ))
        );
    }

    #[test]
    fn a_pipe_whose_server_is_unknown_is_not_read() {
        let pid = std::process::id().wrapping_add(16);
        let _server = make_pipe(&cvars_pipe_name(pid));
        assert_eq!(
            read_cvars_from(pid, |_| None),
            Err(CvarAskError::UnknownServer(cvars_pipe_name(pid)))
        );
    }

    /// Who serves the name is only known once it is open, so a process that
    /// took it first must get nothing from the open itself. Its pipe is
    /// two-way, in message mode: the kind that could read a client.
    #[test]
    fn a_pipes_server_cannot_act_as_studios_user() {
        use std::os::windows::io::AsRawHandle;
        #[link(name = "advapi32")]
        unsafe extern "system" {
            fn ImpersonateNamedPipeClient(pipe: *mut std::ffi::c_void) -> i32;
            fn RevertToSelf() -> i32;
        }
        const ERROR_CANNOT_IMPERSONATE: i32 = 1368;
        const PIPE_ACCESS_DUPLEX: u32 = 3;
        const PIPE_TYPE_AND_READMODE_MESSAGE: u32 = 4 | 2;
        let name = cvars_pipe_name(std::process::id().wrapping_add(20));
        let server = make_pipe_as(&name, PIPE_ACCESS_DUPLEX, PIPE_TYPE_AND_READMODE_MESSAGE);
        let client = open_pipe(&name, Duration::from_millis(150));
        assert!(matches!(client, Ok(Ok(_))));
        // SAFETY: a pipe this test owns; the impersonation, if any, ends here.
        let (allowed, error) = unsafe {
            let allowed = ImpersonateNamedPipeClient(server.as_raw_handle());
            let error = std::io::Error::last_os_error().raw_os_error();
            RevertToSelf();
            (allowed, error)
        };
        assert_eq!((allowed, error), (0, Some(ERROR_CANNOT_IMPERSONATE)));
    }

    #[test]
    fn a_game_that_never_answers_times_out_and_leaves_no_read_running() {
        let name = cvars_pipe_name(std::process::id().wrapping_add(8));
        let _server = make_pipe(&name);
        let pipe = std::fs::OpenOptions::new().read(true).open(&name).unwrap();
        let started = std::time::Instant::now();
        assert_eq!(
            read_bounded(pipe, &name, Duration::from_millis(200)),
            Err(CvarAskError::TimedOut(name.clone()))
        );
        assert!(started.elapsed() < Duration::from_millis(200) + CANCEL_WAIT);
        // The blocked read was cancelled and its thread joined. Only this
        // test reaches read_bounded with a pipe that stays open.
        assert_eq!(READERS.load(Ordering::SeqCst), 0);
    }
}
