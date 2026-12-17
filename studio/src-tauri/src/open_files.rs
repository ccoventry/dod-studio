//! Files Windows hands DoD Studio to open (#528): a `.dodstudio` project
//! double-clicked in Explorer, or a `.dem` opened through Open With.
//!
//! Windows starts `dod-studio.exe "<path>"`. The path is read from the command
//! line at startup and kept in [`PendingOpenFiles`] until the window asks for
//! it (`take_open_files`), so the page opens it with the same code as File →
//! Load Project, once its own startup is done.
//!
//! A second double-click while Studio runs starts a second copy. That copy
//! hands its paths to the running one over a named pipe and exits. The pipe is
//! named after this exe's path, so an installed Studio and a dev build never
//! take each other's files, and a launch with no file to open still opens a
//! window of its own, as before.
//!
//! Every copy takes the pipe or hands its files over as its very first step
//! ([`claim_or_forward`]), before the app is built: Explorer starts one copy
//! per file within milliseconds when several are opened while Studio is not
//! running, and the one that takes the pipe first collects the others' files,
//! so they open in one window (#2051).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

#[cfg(windows)]
use crate::messages;
use analysis::fnv1a::fnv1a_hash;
use lock_recover::write_or_recover;

/// Emitted to the page when the running copy is handed files: it then calls
/// `take_open_files`.
pub const OPEN_FILES_EVENT: &str = "open_files_pending";

/// Extensions Studio opens from the command line: projects (`.dodstudio`, and
/// `.json` for projects saved before #528) and demos.
const OPENABLE_EXTENSIONS: [&str; 3] = ["dodstudio", "json", "dem"];

/// The longest request read from the pipe: many paths, with room to spare.
#[cfg(windows)]
const MAX_REQUEST: u64 = 256 * 1024;

/// How long a copy keeps trying to hand its files to the running one while
/// every pipe instance is taken, before it opens them in its own window. The
/// running copy reads a request in well under a millisecond, so only a copy
/// that stopped serving runs this out (#2052).
#[cfg(windows)]
const FORWARD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// How often a copy that found the pipe taken tries to take it again.
#[cfg(windows)]
const TAKE_RETRY: std::time::Duration = std::time::Duration::from_secs(1);

/// How long the running copy waits for one request to arrive in full. A
/// sender writes its request as soon as it connects, so only a client that
/// connected and went silent runs this out; it is then dropped, so it cannot
/// hold up every later sender (#2079's review).
#[cfg(windows)]
const READ_DEADLINE: std::time::Duration = std::time::Duration::from_secs(2);

/// How long the pipe stays quiet before the files handed over since the last
/// quiet spell are logged, as one line per burst rather than one per copy.
#[cfg(windows)]
const BURST_QUIET: std::time::Duration = std::time::Duration::from_secs(1);

/// The longest stretch of a burst that never goes quiet before its count so
/// far is logged anyway (a script, or a long selection on a slow disk).
#[cfg(windows)]
const BURST_CAP: std::time::Duration = std::time::Duration::from_secs(10);

/// Files waiting for the page to open them, oldest first. Clones share one
/// list: the pipe server fills it before the app exists (#2051).
#[derive(Default, Clone)]
pub struct PendingOpenFiles(Arc<RwLock<Vec<String>>>);

impl PendingOpenFiles {
    pub fn new(paths: &[PathBuf]) -> Self {
        let pending = Self::default();
        pending.push(paths);
        pending
    }

    // A list of paths is still whole after a panic mid-push, so a poisoned
    // lock keeps the files rather than dropping them.
    pub fn push(&self, paths: &[PathBuf]) {
        // A path that isn't valid UTF-16 can't reach the page as a string.
        write_or_recover(&self.0).extend(paths.iter().filter_map(|p| p.to_str()).map(String::from));
    }

    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *write_or_recover(&self.0))
    }
}

/// The files to open out of a command line: every argument after the exe that
/// isn't a flag and has an openable extension, made absolute against `cwd`.
pub fn openable_paths<I: IntoIterator<Item = OsString>>(args: I, cwd: &Path) -> Vec<PathBuf> {
    args.into_iter()
        .skip(1)
        .filter(|arg| !arg.to_string_lossy().starts_with('-'))
        .map(PathBuf::from)
        .filter(|path| is_openable(path))
        .map(|path| {
            if path.is_absolute() {
                path
            } else {
                cwd.join(path)
            }
        })
        .collect()
}

fn is_openable(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        OPENABLE_EXTENSIONS
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}

#[tauri::command]
pub fn take_open_files(pending: tauri::State<'_, PendingOpenFiles>) -> Vec<String> {
    pending.take()
}

/// The pipe the copy of Studio at `exe` serves: one per exe path and user.
pub fn pipe_name(exe: &Path, user: &str) -> String {
    let key = format!("{}|{}", exe.to_string_lossy().to_lowercase(), user);
    format!(
        r"\\.\pipe\dodstudio-open-{:016x}",
        fnv1a_hash(key.as_bytes())
    )
}

/// This exe's pipe, or `None` when the exe path can't be read.
#[cfg(windows)]
pub fn own_pipe_name() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(pipe_name(
        &exe,
        &std::env::var("USERNAME").unwrap_or_default(),
    ))
}

/// What a second copy sends: one `open <path>` line per file.
fn request_text(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| format!("open {}\n", p.display()))
        .collect()
}

/// The files a request names: absolute paths with an openable extension.
/// Anything else on a line is ignored.
fn parse_request(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|line| line.trim_end_matches('\r').strip_prefix("open "))
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && is_openable(path))
        .collect()
}

/// What a copy of Studio does about the pipe at startup ([`claim_or_forward`]).
#[cfg(windows)]
pub enum Launch {
    /// The running copy took this copy's files: this copy exits.
    Forwarded,
    /// This copy took the pipe: it serves it from now on, so its window
    /// collects the files of every copy started after it.
    Serving(PipeServer),
    /// This copy opens a window of its own: another copy serves the pipe but
    /// this one has no files for it (a bare launch), or could not reach it,
    /// or the pipe could not be made. It serves the pipe once it can take it,
    /// so a Studio closed and opened again while the old copy is still
    /// closing, or a second window opened beside it, gets files once the
    /// other copy has gone.
    Alone(PipeServer),
}

/// Why [`forward_to_running`] could not hand the files over.
#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HandoverFailed {
    /// Every pipe instance stayed taken for `waited`: the running copy has
    /// stopped serving (#2052).
    TimedOut { waited: std::time::Duration },
    /// The pipe could not be opened or written, with this error code (2: no
    /// copy serves it).
    Failed(u32),
}

/// The pipe, served by this copy once [`PipeServer::serve`] runs.
#[cfg(windows)]
pub struct PipeServer {
    wide_name: Vec<u16>,
    /// The name's first instance, or `None` while another copy holds it.
    first: Option<std::os::windows::io::OwnedHandle>,
}

/// Takes `pipe` for this copy, or hands `paths` to the copy that has it.
///
/// Taking the pipe comes first, and in one step (`FILE_FLAG_FIRST_PIPE_INSTANCE`):
/// of several copies started together only one can get it, and the others
/// find its instance already there, even before the winner's window exists
/// (#2051). A copy that loses but cannot reach the winner (it was closing)
/// tries once more to take the name, then opens its own window. Logs why the
/// handover failed whenever it does.
#[cfg(windows)]
pub fn claim_or_forward(pipe: &str, paths: &[PathBuf]) -> Launch {
    let wide_name: Vec<u16> = pipe.encode_utf16().chain([0]).collect();
    let refused = match make_pipe(&wide_name, PipeInstance::First) {
        Ok(first) => return Launch::Serving(PipeServer::taken(wide_name, first)),
        Err(code) => code,
    };
    if paths.is_empty() {
        return Launch::Alone(PipeServer::not_taken(wide_name));
    }
    let failed = match forward_to_running(pipe, paths) {
        Ok(()) => return Launch::Forwarded,
        Err(failed) => failed,
    };
    if let Ok(first) = make_pipe(&wide_name, PipeInstance::First) {
        native::log_markdown(&messages::open_with::took_pipe_after_failed_handover(
            handover_reason(failed),
        ));
        return Launch::Serving(PipeServer::taken(wide_name, first));
    }
    native::log_markdown(&messages::open_with::first_pipe_refused(
        handover_reason(failed),
        refused,
    ));
    Launch::Alone(PipeServer::not_taken(wide_name))
}

/// The log's words for why a handover failed.
#[cfg(windows)]
fn handover_reason(failed: HandoverFailed) -> String {
    match failed {
        HandoverFailed::TimedOut { waited } => {
            messages::open_with::handover_timed_out(waited.as_secs_f64())
        }
        HandoverFailed::Failed(code) => messages::open_with::handover_error(code),
    }
}

/// Hands `paths` to the copy of Studio serving `pipe`. An error when none is
/// running, or it couldn't be reached within [`FORWARD_TIMEOUT`]: this copy
/// then opens them itself.
#[cfg(windows)]
fn forward_to_running(pipe: &str, paths: &[PathBuf]) -> Result<(), HandoverFailed> {
    forward_within(pipe, paths, FORWARD_TIMEOUT)
}

/// [`forward_to_running`], giving up on a pipe that stays busy for `timeout`.
#[cfg(windows)]
fn forward_within(
    pipe: &str,
    paths: &[PathBuf],
    timeout: std::time::Duration,
) -> Result<(), HandoverFailed> {
    use std::io::Write;
    let wide_name: Vec<u16> = pipe.encode_utf16().chain([0]).collect();
    let started = std::time::Instant::now();
    let deadline = started + timeout;
    loop {
        match std::fs::OpenOptions::new().write(true).open(pipe) {
            Ok(mut client) => {
                // Lets the running copy bring its window to the front.
                // Explorer started this process, so this one may set the
                // foreground window and the running copy may not.
                // Safety: no pointers; ASFW_ANY names no particular process.
                unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                return client
                    .write_all(request_text(paths).as_bytes())
                    .and_then(|()| client.flush())
                    .map_err(|e| HandoverFailed::Failed(os_code(&e)));
            }
            // Every instance is taken (a burst of senders): wait until the
            // running copy offers the next one, however long the queue,
            // rather than a fixed number of tries (#2052).
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                if left.is_zero() {
                    return Err(HandoverFailed::TimedOut {
                        waited: started.elapsed(),
                    });
                }
                let wait_ms = u32::try_from(left.as_millis()).unwrap_or(u32::MAX).max(1);
                // Safety: a NUL-terminated name; no other pointers.
                let offered = unsafe { WaitNamedPipeW(wide_name.as_ptr(), wait_ms) } != 0;
                if !offered {
                    // The wait failed outright (the name went away between
                    // the open and the wait): the next open says which, and
                    // the pause keeps a failure that repeats from spinning.
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
            Err(e) => return Err(HandoverFailed::Failed(os_code(&e))),
        }
    }
}

/// The Windows error code behind `e`, or 0 when it has none.
#[cfg(windows)]
fn os_code(e: &std::io::Error) -> u32 {
    e.raw_os_error()
        .and_then(|code| u32::try_from(code).ok())
        .unwrap_or(0)
}

#[cfg(windows)]
impl PipeServer {
    fn taken(wide_name: Vec<u16>, first: std::os::windows::io::OwnedHandle) -> Self {
        Self {
            wide_name,
            first: Some(first),
        }
    }

    fn not_taken(wide_name: Vec<u16>) -> Self {
        Self {
            wide_name,
            first: None,
        }
    }

    /// Serves the pipe on a thread of its own, calling `on_files` with each
    /// request's files, and logs the handed-over files once per burst from
    /// another thread ([`log_bursts`]).
    pub fn serve<F>(self, on_files: F)
    where
        F: Fn(Vec<PathBuf>) + Send + 'static,
    {
        let (tally, requests) = std::sync::mpsc::channel();
        // Without it the files still open; only their log line is lost.
        if let Err(err) = std::thread::Builder::new()
            .name("open-files-log".into())
            .spawn(move || {
                log_bursts(&requests, BURST_QUIET, BURST_CAP, |line| {
                    native::log_markdown(&line);
                });
            })
        {
            native::log_markdown(&messages::open_with::log_thread_failed(err));
        }
        // Without it this copy serves nothing for its whole life, and every
        // later copy opens a window of its own: say so.
        if let Err(err) = std::thread::Builder::new()
            .name("open-files-server".into())
            .spawn(move || serve_loop(self, on_files, &tally))
        {
            native::log_markdown(&messages::open_with::server_thread_failed(err));
        }
    }

    /// Serves the pipe into `pending`. Once `app` holds the app (its `setup`
    /// fills it), each request also tells the page and brings the window to
    /// the front; before that the page takes the files at its own start.
    pub fn serve_into(
        self,
        pending: PendingOpenFiles,
    ) -> Arc<std::sync::OnceLock<tauri::AppHandle>> {
        let app: Arc<std::sync::OnceLock<tauri::AppHandle>> = Arc::default();
        let slot = Arc::clone(&app);
        self.serve(move |files| {
            pending.push(&files);
            let Some(handle) = slot.get() else {
                return;
            };
            use tauri::{Emitter, Manager};
            let _ = handle.emit(OPEN_FILES_EVENT, ());
            if let Some(window) = handle.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        });
        app
    }
}

/// Which instance of the pipe [`make_pipe`] makes.
#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum PipeInstance {
    /// The name's first instance: refused when another copy already serves it.
    First,
    /// Another instance of a name this copy serves.
    Next,
}

/// The pipe's next instance, or the error code that refused it. A client can
/// open it from here on, before [`wait_for_client`] waits for one.
#[cfg(windows)]
fn make_pipe(
    wide_name: &[u16],
    which: PipeInstance,
) -> Result<std::os::windows::io::OwnedHandle, u32> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    let flags = PIPE_ACCESS_INBOUND
        | if which == PipeInstance::First {
            FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            0
        };
    // Safety: a NUL-terminated name, no security attributes (the default
    // DACL: only this user and the system can write to it).
    let raw = unsafe {
        CreateNamedPipeW(
            wide_name.as_ptr(),
            flags,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            0,
            64 * 1024,
            0,
            std::ptr::null_mut(),
        )
    };
    if raw == INVALID_HANDLE_VALUE {
        // Safety: no pointers.
        return Err(unsafe { GetLastError() });
    }
    // Safety: a pipe handle nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

/// Waits for `pipe`'s client, or gives the error code the wait failed with.
/// `ERROR_NO_DATA` is a client that wrote and let go before the wait began:
/// its message is still there to read (#1989). This is the normal path for
/// about half of a burst of requests, because the next instance is made
/// before a request is read, so a sender can use it long before the wait.
#[cfg(windows)]
fn wait_for_client(pipe: &std::os::windows::io::OwnedHandle) -> Result<(), u32> {
    use std::os::windows::io::AsRawHandle;
    // Safety: a handle `pipe` owns; blocks until a client connects.
    let connected = unsafe { ConnectNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut()) } != 0;
    if connected {
        return Ok(());
    }
    // Safety: no pointers.
    match unsafe { GetLastError() } {
        ERROR_PIPE_CONNECTED | ERROR_NO_DATA => Ok(()),
        other => Err(other),
    }
}

/// Why [`read_request`] dropped a client still connected at its deadline.
#[cfg(windows)]
#[derive(Debug, PartialEq, Eq)]
enum Dropped {
    /// It sent nothing.
    Silent,
    /// It sent this many bytes, stopping mid-line.
    Cut(usize),
}

/// Reads `pipe`'s client until it lets go, then closes the pipe. A client
/// still connected at `deadline` is let go so it cannot hold up every later
/// sender: what it sent is kept when it ends with a newline (a whole request,
/// written in one go, from a copy held up before closing its end; #2079's
/// review), and dropped when it is empty or stops mid-line (that copy's next
/// write fails, so it opens its files itself).
///
/// Reads only what has arrived (`PeekNamedPipe`), so the thread never sits
/// in a read that only the client could end.
#[cfg(windows)]
fn read_request(
    pipe: std::os::windows::io::OwnedHandle,
    deadline: std::time::Duration,
) -> Result<Vec<u8>, Dropped> {
    use std::io::Read;
    use std::os::windows::io::AsRawHandle;
    let give_up = std::time::Instant::now() + deadline;
    let mut file = std::fs::File::from(pipe);
    let mut bytes = Vec::new();
    loop {
        let mut available: u32 = 0;
        // Safety: a pipe handle `file` owns; only `available` is written.
        let peeked = unsafe {
            PeekNamedPipe(
                file.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut available,
                std::ptr::null_mut(),
            )
        } != 0;
        // A peek fails once the client has closed its end and all it wrote
        // has been read (broken pipe), or when the pipe itself fails: either
        // way nothing more will come, so the request is what was read.
        let room = usize::try_from(MAX_REQUEST).unwrap_or(usize::MAX) - bytes.len();
        if !peeked || room == 0 {
            return Ok(bytes);
        }
        if available > 0 {
            let start = bytes.len();
            let want = room.min(usize::try_from(available).unwrap_or(room));
            bytes.resize(start + want, 0);
            match file.read(&mut bytes[start..]) {
                Ok(read) => bytes.truncate(start + read),
                Err(_) => {
                    bytes.truncate(start);
                    return Ok(bytes);
                }
            }
            continue;
        }
        if std::time::Instant::now() >= give_up {
            return match bytes.last() {
                Some(b'\n') => Ok(bytes),
                Some(_) => Err(Dropped::Cut(bytes.len())),
                None => Err(Dropped::Silent),
            };
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// The name's first instance, once the copy holding it has gone: tries every
/// [`TAKE_RETRY`].
#[cfg(windows)]
fn take_when_free(wide_name: &[u16]) -> std::os::windows::io::OwnedHandle {
    loop {
        if let Ok(pipe) = make_pipe(wide_name, PipeInstance::First) {
            return pipe;
        }
        std::thread::sleep(TAKE_RETRY);
    }
}

/// Logs the files handed over: requests (each a count of files) that come
/// less than `quiet` apart are one burst. Its first request is logged at once,
/// so the burst comes before the page's own lines and is in the log even if
/// Studio closes straight after; its total once the pipe has been quiet that
/// long, or every `cap` while it never goes quiet (#2079's review). Ends when
/// `requests` has no sender left, logging what it has counted.
#[cfg(windows)]
fn log_bursts(
    requests: &std::sync::mpsc::Receiver<usize>,
    quiet: std::time::Duration,
    cap: std::time::Duration,
    log: impl Fn(String),
) {
    while let Ok(first) = requests.recv() {
        log(messages::open_with::files_arriving(first));
        let (mut files, mut copies) = (first, 1);
        let mut stretch = std::time::Instant::now();
        while let Ok(more) = requests.recv_timeout(quiet) {
            files += more;
            copies += 1;
            if stretch.elapsed() >= cap {
                log(messages::open_with::files_handed_over(files, copies));
                (files, copies) = (0, 0);
                stretch = std::time::Instant::now();
            }
        }
        if copies > 0 {
            log(messages::open_with::files_handed_over(files, copies));
        }
    }
}

#[cfg(windows)]
fn serve_loop<F: Fn(Vec<PathBuf>)>(
    server: PipeServer,
    on_files: F,
    tally: &std::sync::mpsc::Sender<usize>,
) {
    let PipeServer {
        wide_name: wide,
        first,
    } = server;
    let mut next = match first {
        Some(pipe) => pipe,
        None => {
            let waiting = std::time::Instant::now();
            let pipe = take_when_free(&wide);
            native::log_markdown(&messages::open_with::took_pipe_once_free(
                waiting.elapsed().as_secs(),
            ));
            pipe
        }
    };
    let mut logged_failure = false;
    loop {
        let current = next;
        let waited = wait_for_client(&current);
        // The next instance exists before this request is read, so a sender
        // in between never finds the name gone and opens its own window.
        next = loop {
            match make_pipe(&wide, PipeInstance::Next) {
                Ok(pipe) => break pipe,
                Err(code) => {
                    if !std::mem::replace(&mut logged_failure, true) {
                        native::log_markdown(&messages::open_with::pipe_create_failed(code));
                    }
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
            }
        };
        if let Err(code) = waited {
            if !std::mem::replace(&mut logged_failure, true) {
                native::log_markdown(&messages::open_with::pipe_wait_failed(code));
            }
            // An error that repeats must not spin a core.
            std::thread::sleep(std::time::Duration::from_millis(100));
            continue;
        }
        let request = match read_request(current, READ_DEADLINE) {
            Ok(request) => request,
            Err(dropped) => {
                let secs = READ_DEADLINE.as_secs();
                native::log_markdown(&match dropped {
                    Dropped::Silent => messages::open_with::silent_client_dropped(secs),
                    Dropped::Cut(bytes) => messages::open_with::cut_request_dropped(bytes, secs),
                });
                continue;
            }
        };
        let files = parse_request(&String::from_utf8_lossy(&request));
        if !files.is_empty() {
            // The log thread may be gone (it could not start): the files
            // still open.
            let _ = tally.send(files.len());
            on_files(files);
        }
    }
}

#[cfg(windows)]
const PIPE_ACCESS_INBOUND: u32 = 0x1;
#[cfg(windows)]
const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
#[cfg(windows)]
const PIPE_TYPE_BYTE: u32 = 0;
#[cfg(windows)]
const PIPE_READMODE_BYTE: u32 = 0;
#[cfg(windows)]
const PIPE_WAIT: u32 = 0;
#[cfg(windows)]
const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x8;
#[cfg(windows)]
const PIPE_UNLIMITED_INSTANCES: u32 = 255;
#[cfg(windows)]
const ERROR_PIPE_CONNECTED: u32 = 535;
#[cfg(windows)]
const ERROR_NO_DATA: u32 = 232;
#[cfg(windows)]
const ERROR_PIPE_BUSY: i32 = 231;
#[cfg(windows)]
const ASFW_ANY: u32 = u32::MAX;
#[cfg(windows)]
const INVALID_HANDLE_VALUE: *mut std::ffi::c_void = -1isize as *mut std::ffi::c_void;

#[cfg(windows)]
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
    fn ConnectNamedPipe(pipe: *mut std::ffi::c_void, overlapped: *mut std::ffi::c_void) -> i32;
    fn WaitNamedPipeW(name: *const u16, timeout_ms: u32) -> i32;
    fn PeekNamedPipe(
        pipe: *mut std::ffi::c_void,
        buffer: *mut std::ffi::c_void,
        buffer_size: u32,
        bytes_read: *mut u32,
        total_available: *mut u32,
        bytes_left_this_message: *mut u32,
    ) -> i32;
    fn GetLastError() -> u32;
}

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" {
    fn AllowSetForegroundWindow(process_id: u32) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn a_double_clicked_project_is_opened() {
        let cwd = Path::new(r"C:\Work");
        assert_eq!(
            openable_paths(
                args(&[r"C:\Apps\dod-studio.exe", r"D:\Movies\WSOD25.dodstudio"]),
                cwd
            ),
            [PathBuf::from(r"D:\Movies\WSOD25.dodstudio")]
        );
    }

    #[test]
    fn only_projects_and_demos_are_opened() {
        let cwd = Path::new(r"C:\Work");
        let got = openable_paths(
            args(&[
                "dod-studio.exe",
                "--some-flag",
                r"D:\a.DODSTUDIO",
                r"D:\old.json",
                r"D:\match.dem",
                r"D:\notes.txt",
                r"D:\no_extension",
            ]),
            cwd,
        );
        assert_eq!(
            got,
            [
                PathBuf::from(r"D:\a.DODSTUDIO"),
                PathBuf::from(r"D:\old.json"),
                PathBuf::from(r"D:\match.dem"),
            ]
        );
    }

    #[test]
    fn the_exe_itself_and_a_bare_launch_open_nothing() {
        let cwd = Path::new(r"C:\Work");
        assert!(openable_paths(args(&[r"C:\Apps\x.dem"]), cwd).is_empty());
        assert!(openable_paths(args(&[]), cwd).is_empty());
    }

    #[test]
    fn a_relative_path_is_read_against_the_launch_folder() {
        let cwd = Path::new(r"C:\Work");
        assert_eq!(
            openable_paths(args(&["dod-studio.exe", r"projects\a.dodstudio"]), cwd),
            [PathBuf::from(r"C:\Work\projects\a.dodstudio")]
        );
    }

    #[test]
    fn a_request_carries_its_paths_and_nothing_else() {
        let paths = [
            PathBuf::from(r"D:\Movies\WSOD 25.dodstudio"),
            PathBuf::from(r"D:\demos\match.dem"),
        ];
        assert_eq!(parse_request(&request_text(&paths)), paths);
        assert!(parse_request("open relative.dem\nhello\r\nopen C:\\x.exe\n").is_empty());
        assert_eq!(
            parse_request("open D:\\a.dodstudio\r\n"),
            [PathBuf::from(r"D:\a.dodstudio")]
        );
    }

    #[test]
    fn pending_files_are_taken_once() {
        let pending = PendingOpenFiles::new(&[PathBuf::from(r"D:\a.dodstudio")]);
        pending.push(&[PathBuf::from(r"D:\b.dem")]);
        assert_eq!(pending.take(), [r"D:\a.dodstudio", r"D:\b.dem"]);
        assert!(pending.take().is_empty());
    }

    #[test]
    fn each_exe_and_user_has_its_own_pipe() {
        let installed = Path::new(r"C:\Users\x\AppData\Local\DoD Studio\dod-studio.exe");
        let dev = Path::new(r"D:\src\dod-studio\target\debug\dod-studio.exe");
        assert_eq!(
            pipe_name(installed, "x"),
            pipe_name(
                Path::new(r"c:\users\X\appdata\local\dod studio\DOD-STUDIO.EXE"),
                "x"
            )
        );
        assert_ne!(pipe_name(installed, "x"), pipe_name(dev, "x"));
        assert_ne!(pipe_name(installed, "x"), pipe_name(installed, "y"));
        assert!(pipe_name(installed, "x").starts_with(r"\\.\pipe\dodstudio-open-"));
    }

    /// A real round trip: a second copy's files reach the running one.
    #[cfg(windows)]
    #[test]
    fn a_second_copy_hands_its_files_to_the_running_one() {
        let pipe = pipe_name(
            Path::new(&format!("test-{}", std::process::id())),
            "open-files-test",
        );
        let (tx, rx) = std::sync::mpsc::channel();
        serve(pipe.clone(), move |files| {
            let _ = tx.send(files);
        });
        let files = [PathBuf::from(r"D:\Movies\a.dodstudio")];
        let mut sent = false;
        for _ in 0..50 {
            if forward_to_running(&pipe, &files).is_ok() {
                sent = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(sent, "the server never opened its pipe");
        let got = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the server never passed the files on");
        assert_eq!(got, files);
        // Nothing serves this name: the copy opens its files itself.
        assert!(forward_to_running(r"\\.\pipe\dodstudio-open-nobody-serves-this", &files).is_err());
    }

    /// The real pipe, with a client that has written and gone before the
    /// server waits for one (#1989).
    #[cfg(windows)]
    #[test]
    fn a_client_that_left_before_the_wait_is_still_read() {
        use std::io::Write;
        let name = pipe_name(
            Path::new(&format!("early-{}", std::process::id())),
            "open-files-test",
        );
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let pipe = make_pipe(&wide, PipeInstance::First).unwrap();
        let mut client = std::fs::OpenOptions::new().write(true).open(&name).unwrap();
        client.write_all(b"open D:\\a.dem\n").unwrap();
        drop(client);
        assert_eq!(wait_for_client(&pipe), Ok(()));
        assert_eq!(
            read_request(pipe, READ_DEADLINE).as_deref(),
            Ok(&b"open D:\\a.dem\n"[..])
        );
    }

    /// A pipe's first instance with a client that has written `sent` and
    /// still holds its end, as a copy held up before closing it does.
    #[cfg(windows)]
    fn held_client(tag: &str, sent: &[u8]) -> (std::os::windows::io::OwnedHandle, std::fs::File) {
        use std::io::Write;
        let name = pipe_name(
            Path::new(&format!("{tag}-{}", std::process::id())),
            "open-files-test",
        );
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let pipe = make_pipe(&wide, PipeInstance::First).unwrap();
        let mut client = std::fs::OpenOptions::new().write(true).open(&name).unwrap();
        client.write_all(sent).unwrap();
        assert_eq!(wait_for_client(&pipe), Ok(()));
        (pipe, client)
    }

    /// A whole request from a client that has not let go by the deadline is
    /// kept, not thrown away (#2079 review round 2).
    #[cfg(windows)]
    #[test]
    fn a_whole_request_from_a_client_still_holding_its_end_is_kept() {
        let (pipe, _client) = held_client("whole", b"open D:\\a.dem\n");
        assert_eq!(
            read_request(pipe, std::time::Duration::from_millis(200)).as_deref(),
            Ok(&b"open D:\\a.dem\n"[..])
        );
    }

    /// A request cut mid-line, and a client that sent nothing, are dropped at
    /// the deadline, each named for what it was.
    #[cfg(windows)]
    #[test]
    fn a_cut_or_empty_request_is_dropped_and_says_which() {
        let deadline = std::time::Duration::from_millis(200);
        let (pipe, _client) = held_client("cut", b"open D:\\a.d");
        assert_eq!(read_request(pipe, deadline), Err(Dropped::Cut(11)));
        let (pipe, _client) = held_client("empty", b"");
        assert_eq!(read_request(pipe, deadline), Err(Dropped::Silent));
    }

    /// A wait that fails reports its error code instead of passing as a
    /// client (here a handle that is not a pipe).
    #[cfg(windows)]
    #[test]
    fn a_failed_wait_gives_its_error_code() {
        let not_a_pipe = std::os::windows::io::OwnedHandle::from(
            std::fs::File::open(std::env::current_exe().unwrap()).unwrap(),
        );
        assert!(wait_for_client(&not_a_pipe).is_err());
        // A second first instance of a served name is refused with a code.
        let name = pipe_name(
            Path::new(&format!("twice-{}", std::process::id())),
            "open-files-test",
        );
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let _held = make_pipe(&wide, PipeInstance::First).unwrap();
        assert!(make_pipe(&wide, PipeInstance::First).is_err());
    }

    /// Takes `pipe` as a starting copy does and serves it into `on_files`.
    #[cfg(windows)]
    fn serve<F: Fn(Vec<PathBuf>) + Send + 'static>(pipe: String, on_files: F) {
        match claim_or_forward(&pipe, &[]) {
            Launch::Serving(server) => server.serve(on_files),
            _ => panic!("the test's pipe was already taken"),
        }
    }

    /// Several copies started at the same moment while none runs, as
    /// Explorer starts one per file: one takes the pipe, every other one
    /// hands it its file, and none opens a window of its own (#2051).
    #[cfg(windows)]
    #[test]
    fn copies_started_together_end_up_in_one() {
        const COPIES: usize = 15;
        let pipe = pipe_name(
            Path::new(&format!("together-{}", std::process::id())),
            "open-files-test",
        );
        let start = Arc::new(std::sync::Barrier::new(COPIES));
        let (tx, rx) = std::sync::mpsc::channel::<Vec<PathBuf>>();
        let copies: Vec<_> = (0..COPIES)
            .map(|n| {
                let (pipe, start, tx) = (pipe.clone(), Arc::clone(&start), tx.clone());
                std::thread::spawn(move || {
                    let file = PathBuf::from(format!(r"D:\demos\{n}.dem"));
                    start.wait();
                    match claim_or_forward(&pipe, std::slice::from_ref(&file)) {
                        Launch::Serving(server) => {
                            // Its own file is opened from its command line.
                            let _ = tx.send(vec![file]);
                            server.serve(move |files| {
                                let _ = tx.send(files);
                            });
                            "serving"
                        }
                        Launch::Forwarded => "forwarded",
                        Launch::Alone(_) => "alone",
                    }
                })
            })
            .collect();
        let outcomes: Vec<&str> = copies.into_iter().map(|c| c.join().unwrap()).collect();
        assert_eq!(
            outcomes.iter().filter(|&&o| o == "serving").count(),
            1,
            "{outcomes:?}"
        );
        assert_eq!(
            outcomes.iter().filter(|&&o| o == "forwarded").count(),
            COPIES - 1,
            "{outcomes:?}"
        );
        let mut got: Vec<PathBuf> = (0..COPIES)
            .flat_map(|_| rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap())
            .collect();
        got.sort();
        let mut want: Vec<PathBuf> = (0..COPIES)
            .map(|n| PathBuf::from(format!(r"D:\demos\{n}.dem")))
            .collect();
        want.sort();
        assert_eq!(got, want);
    }

    /// Senders that find every instance taken for well over a second, while
    /// the running copy is held up handling an earlier request, still get
    /// through instead of opening a window of their own (#2052).
    #[cfg(windows)]
    #[test]
    fn a_sender_waits_out_a_server_held_up_for_over_a_second() {
        let pipe = pipe_name(
            Path::new(&format!("held-{}", std::process::id())),
            "open-files-test",
        );
        let (tx, rx) = std::sync::mpsc::channel();
        serve(pipe.clone(), move |files| {
            // The first request holds the server up for 1.5 s.
            if files == [PathBuf::from(r"D:\first.dem")] {
                std::thread::sleep(std::time::Duration::from_millis(1500));
            }
            let _ = tx.send(files);
        });
        assert!(forward_to_running(&pipe, &[PathBuf::from(r"D:\first.dem")]).is_ok());
        // One sender takes the instance kept ahead; the others find none.
        let senders: Vec<_> = (0..3)
            .map(|n| {
                let pipe = pipe.clone();
                std::thread::spawn(move || {
                    forward_to_running(&pipe, &[PathBuf::from(format!(r"D:\later{n}.dem"))]).is_ok()
                })
            })
            .collect();
        for sender in senders {
            assert!(sender.join().unwrap(), "a sender gave up on a busy server");
        }
        for _ in 0..4 {
            rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        }
    }

    /// A hundred senders released at the same moment against a server that
    /// takes 10 ms per request: none is refused (#2052).
    #[cfg(windows)]
    #[test]
    fn a_hundred_senders_at_once_all_get_through() {
        const SENDERS: usize = 100;
        let pipe = pipe_name(
            Path::new(&format!("hundred-{}", std::process::id())),
            "open-files-test",
        );
        let (tx, rx) = std::sync::mpsc::channel();
        serve(pipe.clone(), move |files| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            let _ = tx.send(files);
        });
        let start = Arc::new(std::sync::Barrier::new(SENDERS));
        let senders: Vec<_> = (0..SENDERS)
            .map(|n| {
                let (pipe, start) = (pipe.clone(), Arc::clone(&start));
                std::thread::spawn(move || {
                    start.wait();
                    forward_to_running(&pipe, &[PathBuf::from(format!(r"D:\{n}.dem"))]).is_ok()
                })
            })
            .collect();
        let refused = senders
            .into_iter()
            .map(|s| s.join().unwrap())
            .filter(|accepted| !accepted)
            .count();
        assert_eq!(refused, 0, "{refused} of {SENDERS} senders were refused");
        for n in 0..SENDERS {
            rx.recv_timeout(std::time::Duration::from_secs(5))
                .unwrap_or_else(|_| panic!("request {n} never arrived"));
        }
    }

    /// A copy that found the pipe taken (a restart while the old copy is still
    /// closing) serves it once the old copy lets go, so files opened later
    /// still reach a window (#2051).
    #[cfg(windows)]
    #[test]
    fn a_copy_that_found_the_pipe_taken_serves_it_once_free() {
        let pipe = pipe_name(
            Path::new(&format!("restart-{}", std::process::id())),
            "open-files-test",
        );
        let wide: Vec<u16> = pipe.encode_utf16().chain([0]).collect();
        let old_copy = make_pipe(&wide, PipeInstance::First).unwrap();
        let Launch::Alone(server) = claim_or_forward(&pipe, &[]) else {
            panic!("a bare launch beside a running copy took the pipe");
        };
        let (tx, rx) = std::sync::mpsc::channel();
        server.serve(move |files| {
            let _ = tx.send(files);
        });
        drop(old_copy);
        let file = [PathBuf::from(r"D:\later.dem")];
        let mut sent = false;
        for _ in 0..50 {
            if forward_to_running(&pipe, &file).is_ok() {
                sent = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(sent, "the new copy never took the pipe");
        let got = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(got, file);
    }

    /// Opens `pipe` for writing, waiting while every instance is taken.
    #[cfg(windows)]
    fn open_client(pipe: &str) -> std::fs::File {
        for _ in 0..100 {
            match std::fs::OpenOptions::new().write(true).open(pipe) {
                Ok(client) => return client,
                Err(e) if matches!(e.raw_os_error(), Some(ERROR_PIPE_BUSY | 2)) => {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(e) => panic!("could not open the pipe: {e}"),
            }
        }
        panic!("no pipe instance was ever free");
    }

    /// While one request is being read, the next sender finds an instance
    /// already there (so it never opens a window of its own), and its request
    /// is read afterwards, in order (#1989).
    #[cfg(windows)]
    #[test]
    fn a_sender_during_a_read_finds_the_next_instance_and_is_read_after() {
        use std::io::Write;
        let pipe = pipe_name(
            Path::new(&format!("order-{}", std::process::id())),
            "open-files-test",
        );
        let (tx, rx) = std::sync::mpsc::channel();
        serve(pipe.clone(), move |files| {
            let _ = tx.send(files);
        });
        // The first client holds the server in its read.
        let mut first = open_client(&pipe);
        // Opening again succeeds only if the next instance was made before
        // that read began.
        let mut second = open_client(&pipe);
        second.write_all(b"open D:\\b.dem\n").unwrap();
        drop(second);
        first.write_all(b"open D:\\a.dem\n").unwrap();
        drop(first);
        let wait = std::time::Duration::from_secs(5);
        assert_eq!(rx.recv_timeout(wait).unwrap(), [PathBuf::from(r"D:\a.dem")]);
        assert_eq!(rx.recv_timeout(wait).unwrap(), [PathBuf::from(r"D:\b.dem")]);
    }

    /// Back-to-back senders against the real server: every sender is
    /// accepted (none gives up and opens its own window) and every request
    /// reaches `on_files` (#1989).
    #[cfg(windows)]
    #[test]
    fn requests_sent_back_to_back_all_arrive() {
        const SENDS: usize = 50;
        let pipe = pipe_name(
            Path::new(&format!("burst-{}", std::process::id())),
            "open-files-test",
        );
        let (tx, rx) = std::sync::mpsc::channel();
        serve(pipe.clone(), move |files| {
            let _ = tx.send(files);
        });
        let file = [PathBuf::from(r"D:\Movies\a.dodstudio")];
        // The server thread needs a moment to make its first instance.
        let mut accepted = 0;
        for _ in 0..50 {
            if forward_to_running(&pipe, &file).is_ok() {
                accepted = 1;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(accepted, 1, "the server never opened its pipe");
        for _ in 0..SENDS {
            if forward_to_running(&pipe, &file).is_ok() {
                accepted += 1;
            }
        }
        assert_eq!(accepted, SENDS + 1, "a sender was refused");
        for n in 0..accepted {
            rx.recv_timeout(std::time::Duration::from_secs(5))
                .unwrap_or_else(|_| panic!("request {n} of {accepted} never arrived"));
        }
    }

    /// A list a panicking thread left poisoned still keeps and hands out the
    /// files pushed to it (#2079's review).
    #[test]
    fn a_poisoned_list_still_keeps_its_files() {
        let pending = PendingOpenFiles::new(&[PathBuf::from(r"D:\a.dem")]);
        let shared = pending.clone();
        let _ = std::thread::spawn(move || {
            let _guard = shared.0.write().unwrap();
            panic!("poisons the list on purpose");
        })
        .join();
        assert!(pending.0.is_poisoned());
        pending.push(&[PathBuf::from(r"D:\b.dem")]);
        assert_eq!(pending.take(), [r"D:\a.dem", r"D:\b.dem"]);
    }

    /// The name's first instance, held busy by a client of its own: the pipe
    /// exists but has no instance free and no server making another.
    #[cfg(windows)]
    fn busy_pipe(name: &str) -> (std::os::windows::io::OwnedHandle, std::fs::File) {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let holder = make_pipe(&wide, PipeInstance::First).unwrap();
        let client = open_client(name);
        (holder, client)
    }

    /// A client that connects and never writes is dropped after
    /// [`READ_DEADLINE`], and the senders after it still reach `on_files`,
    /// rather than one being lost and the next waiting out the timeout
    /// (#2079's review).
    #[cfg(windows)]
    #[test]
    fn a_silent_client_is_dropped_and_later_senders_get_through() {
        use std::io::Write;
        let pipe = pipe_name(
            Path::new(&format!("silent-{}", std::process::id())),
            "open-files-test",
        );
        let (tx, rx) = std::sync::mpsc::channel();
        serve(pipe.clone(), move |files| {
            let _ = tx.send(files);
        });
        let mut silent = open_client(&pipe);
        let started = std::time::Instant::now();
        let senders: Vec<_> = ["a", "b"]
            .into_iter()
            .map(|n| {
                let pipe = pipe.clone();
                let sender = std::thread::spawn(move || {
                    forward_to_running(&pipe, &[PathBuf::from(format!(r"D:\{n}.dem"))])
                });
                // In order: the first takes the instance kept ahead, the
                // second finds every instance taken.
                std::thread::sleep(std::time::Duration::from_millis(100));
                sender
            })
            .collect();
        // The server alone spends READ_DEADLINE on the silent client: 3 s on
        // top of that leaves a loaded CI runner room (#2079 review round 2),
        // and is still well inside a sender's FORWARD_TIMEOUT wait.
        let bound = READ_DEADLINE + std::time::Duration::from_secs(3);
        let mut got: Vec<PathBuf> = (0..2)
            .flat_map(|_| {
                rx.recv_timeout(bound.saturating_sub(started.elapsed()))
                    .unwrap_or_else(|_| panic!("a sender's file never arrived within {bound:?}"))
            })
            .collect();
        got.sort();
        assert_eq!(
            got,
            [PathBuf::from(r"D:\a.dem"), PathBuf::from(r"D:\b.dem")]
        );
        for sender in senders {
            assert_eq!(sender.join().unwrap(), Ok(()));
        }
        // The server let the silent client go: its write finds the pipe closed.
        assert!(silent.write_all(b"open D:\\late.dem\n").is_err());
    }

    /// A handover that fails says why: a pipe that stays busy times out after
    /// the wait it was given, and a pipe nobody serves fails at once with
    /// error 2 (#2079's review).
    #[cfg(windows)]
    #[test]
    fn a_failed_handover_says_whether_it_timed_out_or_failed() {
        let pipe = pipe_name(
            Path::new(&format!("busy-{}", std::process::id())),
            "open-files-test",
        );
        let _busy = busy_pipe(&pipe);
        let files = [PathBuf::from(r"D:\a.dem")];
        let wait = std::time::Duration::from_millis(200);
        match forward_within(&pipe, &files, wait) {
            Err(HandoverFailed::TimedOut { waited }) => {
                assert!(waited >= wait, "gave up after {waited:?}");
                assert!(waited < std::time::Duration::from_secs(2), "{waited:?}");
            }
            other => panic!("a busy pipe gave {other:?}"),
        }
        assert_eq!(
            forward_within(r"\\.\pipe\dodstudio-open-nobody-serves-this", &files, wait),
            Err(HandoverFailed::Failed(2))
        );
    }

    /// A copy whose handover fails because the copy holding the pipe closed
    /// mid-handover takes the pipe itself, rather than opening a window that
    /// later files never reach (#2079's review).
    #[cfg(windows)]
    #[test]
    fn a_copy_whose_holder_closes_during_the_handover_takes_the_pipe() {
        let pipe = pipe_name(
            Path::new(&format!("closing-{}", std::process::id())),
            "open-files-test",
        );
        let holder = busy_pipe(&pipe);
        let started = std::time::Instant::now();
        let copy = {
            let pipe = pipe.clone();
            std::thread::spawn(move || {
                match claim_or_forward(&pipe, &[PathBuf::from(r"D:\a.dem")]) {
                    Launch::Serving(_) => "serving",
                    Launch::Forwarded => "forwarded",
                    Launch::Alone(_) => "alone",
                }
            })
        };
        std::thread::sleep(std::time::Duration::from_millis(200));
        drop(holder);
        assert_eq!(copy.join().unwrap(), "serving");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "took {:?}",
            started.elapsed()
        );
    }

    /// Requests that come close together are logged as one line with their
    /// counts once the pipe goes quiet, not one line each (#2079's review).
    #[cfg(windows)]
    #[test]
    fn handed_over_files_are_logged_once_per_burst() {
        let (tally, requests) = std::sync::mpsc::channel();
        let (line_tx, lines) = std::sync::mpsc::channel();
        let logger = std::thread::spawn(move || {
            let quiet = std::time::Duration::from_millis(150);
            log_bursts(
                &requests,
                quiet,
                std::time::Duration::from_secs(60),
                |line| {
                    let _ = line_tx.send(line);
                },
            );
        });
        for files in [1, 1, 2] {
            tally.send(files).unwrap();
        }
        let wait = std::time::Duration::from_secs(2);
        assert_eq!(
            lines.recv_timeout(wait).unwrap(),
            messages::open_with::files_arriving(1)
        );
        assert_eq!(
            lines.recv_timeout(wait).unwrap(),
            messages::open_with::files_handed_over(4, 3)
        );
        tally.send(1).unwrap();
        drop(tally);
        logger.join().unwrap();
        assert_eq!(
            lines.try_iter().collect::<Vec<_>>(),
            [
                messages::open_with::files_arriving(1),
                messages::open_with::files_handed_over(1, 1)
            ]
        );
    }

    /// A burst that never goes quiet is logged at its start and again once
    /// it has run for the cap, before the requests stop (#2079 review round
    /// 2).
    #[cfg(windows)]
    #[test]
    fn a_burst_that_never_pauses_is_logged_while_it_runs() {
        let (tally, requests) = std::sync::mpsc::channel();
        let (line_tx, lines) = std::sync::mpsc::channel();
        let logger = std::thread::spawn(move || {
            let quiet = std::time::Duration::from_millis(150);
            log_bursts(
                &requests,
                quiet,
                std::time::Duration::from_millis(300),
                |line| {
                    let _ = line_tx.send(line);
                },
            );
        });
        let first = std::time::Duration::from_secs(2);
        tally.send(1).unwrap();
        assert_eq!(
            lines.recv_timeout(first).unwrap(),
            messages::open_with::files_arriving(1)
        );
        // Every 50 ms for well over the cap, never quiet for 150 ms.
        let mut capped = None;
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            tally.send(1).unwrap();
            if let Ok(line) = lines.try_recv() {
                capped = Some(line);
                break;
            }
        }
        let capped = capped.expect("no line came out while the burst ran");
        assert!(capped.contains("handed over by"), "{capped}");
        drop(tally);
        logger.join().unwrap();
    }
}
