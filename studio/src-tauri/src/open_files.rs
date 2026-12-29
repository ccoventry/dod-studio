//! Files Windows hands DoD Studio to open (#528): a `.dodstudio` project
//! double-clicked in Explorer, or a `.dem` opened through Open With.
//!
//! Windows starts `dod-studio.exe "<path>"`. The path is read from the command
//! line at startup and kept in [`PendingOpenFiles`] until the window asks for
//! it (`take_open_files`), so the page opens it with the same code as File →
//! Load Project, once its own startup is done.
//!
//! A second double-click while Studio runs starts a second copy. That copy
//! hands its paths to the running one over a named pipe and exits once the
//! running copy says it took them (#2080): a running copy that is closing,
//! whose window is not responding, or that is frozen outright takes nothing,
//! and the second copy opens them in a window of its own rather than leave
//! them with a copy that will never open them. The pipe is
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
use std::sync::atomic::{AtomicBool, Ordering};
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

/// The last line of a request from a copy that waits for the running copy to
/// say it took the files (#2080). An older copy's request has no such line,
/// and it is taken without an answer, as before.
const REQUEST_END: &str = "end";

/// The byte the running copy answers with once it has taken a request's files.
#[cfg(windows)]
const TAKEN: u8 = 0x06;

/// How long a copy waits for the running copy to say it took the files
/// before it opens them itself (#2080). The running copy answers as soon as
/// it has read the request and its window's thread has answered
/// ([`MAIN_THREAD_WAIT`]); it may first spend [`READ_DEADLINE`] on a silent
/// client ahead of this one, so the wait is those two and room to spare.
#[cfg(windows)]
const ANSWER_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// How long the running copy waits for its window's thread to answer before
/// it takes a request's files. A healthy window answers within milliseconds;
/// one that doesn't is hung ("Not responding"), and the user may end it with
/// the files still unopened, so the sender opens them itself (#2080).
#[cfg(windows)]
const MAIN_THREAD_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

// A sender must still be waiting when a request held up by a silent client
// ahead of it is answered.
#[cfg(windows)]
const _: () =
    assert!(ANSWER_WAIT.as_millis() > READ_DEADLINE.as_millis() + MAIN_THREAD_WAIT.as_millis());

/// What the pipe keeps of the running copy's answers until a sender reads
/// them, so writing one never waits on the sender.
#[cfg(windows)]
const ANSWER_BUFFER: u32 = 4096;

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

/// Set when this copy opened its files itself because another copy, still
/// there, did not take them ([`Launch::Beside`]), until the page has said so.
#[derive(Default)]
pub struct OpenedBeside(AtomicBool);

impl OpenedBeside {
    #[cfg(windows)]
    pub fn set(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether to say it, once: a page that reloads doesn't say it again.
    pub fn take(&self) -> bool {
        self.0.swap(false, Ordering::Relaxed)
    }
}

/// Whether this window opened beside another one that did not take its files
/// (#2080), for the page to tell the user; true at most once.
#[tauri::command]
pub fn take_opened_beside(beside: tauri::State<'_, OpenedBeside>) -> bool {
    beside.take()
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

/// What a second copy sends: one `open <path>` line per file, then
/// [`REQUEST_END`], which asks the running copy to say it took them.
fn request_text(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| format!("open {}\n", p.display()))
        .chain([format!("{REQUEST_END}\n")])
        .collect()
}

/// Whether a request ends with [`REQUEST_END`]: its sender is still
/// connected, waiting to hear that its files were taken. A path never ends a
/// line on its own, so only the line itself counts.
fn asks_for_answer(request: &[u8]) -> bool {
    let end = format!("{REQUEST_END}\n");
    request == end.as_bytes() || request.ends_with(format!("\n{end}").as_bytes())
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
    /// this one has no files for it (a bare launch), or the pipe could not be
    /// made. It serves the pipe once it can take it,
    /// so a Studio closed and opened again while the old copy is still
    /// closing, or a second window opened beside it, gets files once the
    /// other copy has gone.
    Alone(PipeServer),
    /// As [`Launch::Alone`], but this copy has files that another copy, still
    /// there, did not take: its window says why there are now two (#2080).
    Beside(PipeServer),
}

/// Why [`forward_to_running`] could not hand the files over.
#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HandoverFailed {
    /// Every pipe instance stayed taken for `waited`: the running copy has
    /// stopped serving (#2052).
    TimedOut { waited: std::time::Duration },
    /// The pipe could not be opened or written, with this error code (2: no
    /// copy serves it; 5: refused, by an older copy, whose pipe only takes
    /// requests and never answers (#2080), or by one running elevated).
    Failed(u32),
    /// The running copy read nothing back for `waited`: its pipe thread is
    /// stuck, the whole process frozen or held by a frozen sender ahead of
    /// this one, so this copy opens the files itself (#2080).
    Unanswered { waited: std::time::Duration },
    /// The running copy let go of the pipe without taking the files: it is
    /// closing, or its window is not responding (#2080).
    NotTaken,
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
    let still_refused = match make_pipe(&wide_name, PipeInstance::First) {
        Ok(first) => {
            native::log_markdown(&messages::open_with::took_pipe_after_failed_handover(
                handover_reason(failed),
            ));
            return Launch::Serving(PipeServer::taken(wide_name, first));
        }
        Err(code) => code,
    };
    native::log_markdown(&messages::open_with::first_pipe_refused(
        handover_reason(failed),
        refused,
    ));
    let server = PipeServer::not_taken(wide_name);
    // Any other code: the pipe could not be made, and no other copy has it.
    if still_refused == ERROR_ACCESS_DENIED {
        Launch::Beside(server)
    } else {
        Launch::Alone(server)
    }
}

/// The log's words for why a handover failed.
#[cfg(windows)]
fn handover_reason(failed: HandoverFailed) -> String {
    match failed {
        HandoverFailed::TimedOut { waited } => {
            messages::open_with::handover_timed_out(waited.as_secs_f64())
        }
        HandoverFailed::Failed(code) => messages::open_with::handover_error(code),
        HandoverFailed::Unanswered { waited } => {
            messages::open_with::handover_unanswered(waited.as_secs_f64())
        }
        HandoverFailed::NotTaken => messages::open_with::HANDOVER_NOT_TAKEN.to_string(),
    }
}

/// Hands `paths` to the copy of Studio serving `pipe`. An error when none is
/// running, it couldn't be reached within [`FORWARD_TIMEOUT`], or it didn't
/// say it took them within [`ANSWER_WAIT`]: this copy then opens them itself.
#[cfg(windows)]
fn forward_to_running(pipe: &str, paths: &[PathBuf]) -> Result<(), HandoverFailed> {
    forward_within(pipe, paths, FORWARD_TIMEOUT, ANSWER_WAIT)
}

/// [`forward_to_running`], giving up on a pipe that stays busy for `timeout`,
/// or on a running copy that says nothing for `answer_wait` once it has the
/// request.
#[cfg(windows)]
fn forward_within(
    pipe: &str,
    paths: &[PathBuf],
    timeout: std::time::Duration,
    answer_wait: std::time::Duration,
) -> Result<(), HandoverFailed> {
    let wide_name: Vec<u16> = pipe.encode_utf16().chain([0]).collect();
    let started = std::time::Instant::now();
    let deadline = started + timeout;
    loop {
        // Read as well as write, for the answer. An older copy's pipe takes
        // writes only and refuses this with error 5: it never answers, so
        // its silence can't tell a closing copy from a working one, and the
        // files stay with this copy rather than risk being lost (#2080).
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe)
        {
            Ok(client) => {
                // Lets the running copy bring its window to the front.
                // Explorer started this process, so this one may set the
                // foreground window and the running copy may not.
                // Safety: no pointers; ASFW_ANY names no particular process.
                unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                return hand_over(&client, paths, answer_wait);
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

/// Writes the request for `paths` to the running copy's pipe and waits up to
/// `answer_wait` for it to say it took them.
#[cfg(windows)]
fn hand_over(
    mut client: &std::fs::File,
    paths: &[PathBuf],
    answer_wait: std::time::Duration,
) -> Result<(), HandoverFailed> {
    use std::io::Write;
    client
        .write_all(request_text(paths).as_bytes())
        .and_then(|()| client.flush())
        .map_err(|e| HandoverFailed::Failed(os_code(&e)))?;
    wait_for_answer(client, answer_wait)
}

/// Waits for the running copy's [`TAKEN`]. Reads only what has arrived
/// ([`bytes_waiting`]), so a frozen copy can't hold this one past `wait`.
#[cfg(windows)]
fn wait_for_answer(
    mut client: &std::fs::File,
    wait: std::time::Duration,
) -> Result<(), HandoverFailed> {
    use std::io::Read;
    let started = std::time::Instant::now();
    loop {
        match bytes_waiting(client) {
            // The running copy closed its end unanswered.
            None => return Err(HandoverFailed::NotTaken),
            Some(0) => {}
            Some(_) => {
                let mut answer = [0u8];
                return match client.read(&mut answer) {
                    Ok(1) if answer[0] == TAKEN => Ok(()),
                    _ => Err(HandoverFailed::NotTaken),
                };
            }
        }
        if started.elapsed() >= wait {
            return Err(HandoverFailed::Unanswered {
                waited: started.elapsed(),
            });
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// How many bytes `pipe` holds to read, or `None` once the other end has
/// closed and all it wrote has been read (broken pipe), or the pipe failed.
#[cfg(windows)]
fn bytes_waiting(pipe: &std::fs::File) -> Option<u32> {
    use std::os::windows::io::AsRawHandle;
    let mut available: u32 = 0;
    // Safety: a pipe handle `pipe` owns; only `available` is written.
    let peeked = unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut available,
            std::ptr::null_mut(),
        )
    } != 0;
    peeked.then_some(available)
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
    /// another thread ([`log_bursts`]). Takes no files while `refuse` gives
    /// a reason not to (closing, or a window not responding): a sender that
    /// waits for an answer then opens its files itself (#2080).
    pub fn serve<C, F>(self, refuse: C, on_files: F)
    where
        C: Fn() -> Option<Refusal> + Send + 'static,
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
            .spawn(move || serve_loop(self, &refuse, on_files, &tally))
        {
            native::log_markdown(&messages::open_with::server_thread_failed(err));
        }
    }

    /// Serves the pipe into `pending`. Once `app` holds the app (its `setup`
    /// fills it), each request also tells the page and brings the window to
    /// the front; before that the page takes the files at its own start.
    /// Takes nothing once Studio is closing, or while its window is not
    /// responding ([`refusal`]).
    pub fn serve_into(
        self,
        pending: PendingOpenFiles,
    ) -> Arc<std::sync::OnceLock<tauri::AppHandle>> {
        let app: Arc<std::sync::OnceLock<tauri::AppHandle>> = Arc::default();
        let slot = Arc::clone(&app);
        let checked_app = Arc::clone(&app);
        self.serve(
            move || refusal(&checked_app),
            move |files| {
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
            },
        );
        app
    }
}

/// Why a copy takes no files from a sender now (#2080).
#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// It is on its way out ([`studio_is_closing`]).
    Closing,
    /// Its window's thread did not answer within [`MAIN_THREAD_WAIT`].
    NotResponding,
}

/// Set once Studio has decided to close or restart ([`stop_taking_open_files`]),
/// while its window still exists, and cleared if it stays open after all.
static STOPPED_TAKING: AtomicBool = AtomicBool::new(false);

/// Marks Studio as closing for files opened from Explorer, so from now on
/// another copy opens them in a window of its own (#2080). For the moments
/// between the decision and the window going: the close guard calls it once
/// every close prompt has said close (it then saves the Review marks and the
/// settings, and destroys the window), the updater's restart before it restarts, and the updater's
/// install once the update is unpacked, before it quits Studio. Whichever of
/// them leaves Studio open after all undoes it ([`take_open_files_again`]).
/// Logs it.
#[tauri::command]
pub fn stop_taking_open_files() {
    if !STOPPED_TAKING.swap(true, Ordering::SeqCst) {
        native::log_markdown(crate::messages::open_with::STOPPED_TAKING_FILES);
    }
}

/// Undoes [`stop_taking_open_files`] when Studio stays open: the user kept it
/// open over Review marks that couldn't be saved (#2439), a close's settings
/// save failed or its window did not go (#2012), or an update's installer
/// could not be started. Files opened from Explorer open in this
/// window again. Logs it.
#[tauri::command]
pub fn take_open_files_again() {
    if STOPPED_TAKING.swap(false, Ordering::SeqCst) {
        native::log_markdown(crate::messages::open_with::TAKING_FILES_AGAIN);
    }
}

/// Whether Studio has decided to close or restart ([`stop_taking_open_files`]).
fn stopped_taking_files() -> bool {
    STOPPED_TAKING.load(Ordering::SeqCst)
}

/// Whether this copy is on its way out, so files handed to it now would never
/// open: it has decided to close ([`stop_taking_open_files`]), its main
/// window has gone, or it is past its last window (`stop_renders_for_exit`
/// marks that, #1439). Before the app exists the page is still to come, and
/// takes the files at its start.
#[cfg(windows)]
fn studio_is_closing(app: &std::sync::OnceLock<tauri::AppHandle>) -> bool {
    use tauri::Manager;
    closing_now(
        stopped_taking_files(),
        native::hlcr::renderer::is_exiting(),
        || {
            app.get()
                .is_some_and(|handle| handle.get_webview_window("main").is_none())
        },
    )
}

/// [`studio_is_closing`]'s decision, given what it reads from the app: any
/// one of the three means closing. The window is looked up only when the
/// other two say no.
fn closing_now(stopped: bool, exiting: bool, window_gone: impl FnOnce() -> bool) -> bool {
    stopped || exiting || window_gone()
}

/// Why this copy takes no files now, if it doesn't: it is closing, or its
/// window's thread did not answer a ping within [`MAIN_THREAD_WAIT`]. A hung
/// window still lets this thread take files (showing them is fire-and-forget),
/// but they would wait for a window that may never come back: Windows shows
/// it "Not responding", and the user may end it (#2080). Before the app
/// exists there is no window to ask, and the page takes the files at its
/// start.
#[cfg(windows)]
fn refusal(app: &std::sync::OnceLock<tauri::AppHandle>) -> Option<Refusal> {
    if studio_is_closing(app) {
        return Some(Refusal::Closing);
    }
    let handle = app.get()?.clone();
    let answered = responds_within(
        move |reply| {
            // A failed send drops `reply` unrun, which reads as no answer.
            let _ = handle.run_on_main_thread(reply);
        },
        MAIN_THREAD_WAIT,
    );
    (!answered).then_some(Refusal::NotResponding)
}

/// Whether the thread `ping` hands its callback to runs it within `wait`.
/// `ping` passes the callback on (`run_on_main_thread`); dropping it unrun
/// counts as no answer, at once.
fn responds_within(ping: impl FnOnce(Box<dyn FnOnce() + Send>), wait: std::time::Duration) -> bool {
    let (answer, answered) = std::sync::mpsc::channel();
    ping(Box::new(move || {
        // The waiter may have given up: nobody is left to tell.
        let _ = answer.send(());
    }));
    answered.recv_timeout(wait).is_ok()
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
    // No pipe rather than one other accounts can open (#2080's review).
    // Safety: no pointers.
    let security =
        crate::pipe_security::OwnerOnly::new().ok_or_else(|| unsafe { GetLastError() })?;
    // Duplex, so the running copy can say it took a request (#2080).
    let flags = PIPE_ACCESS_DUPLEX
        | if which == PipeInstance::First {
            FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            0
        };
    // Safety: a NUL-terminated name, and attributes `security` keeps alive
    // until the call returns (only this user and SYSTEM, at this copy's
    // integrity level or above, may open it).
    let raw = unsafe {
        CreateNamedPipeW(
            wide_name.as_ptr(),
            flags,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            ANSWER_BUFFER,
            64 * 1024,
            0,
            security.attributes().cast_mut().cast(),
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

/// Reads `pipe`'s client until it lets go, or until its request ends with
/// [`REQUEST_END`] (it stays connected for the answer, #2080). A client
/// still connected at `deadline` is let go so it cannot hold up every later
/// sender: what it sent is kept when it ends with a newline (a whole request,
/// written in one go, from a copy held up before closing its end; #2079's
/// review), and dropped when it is empty or stops mid-line (that copy's next
/// write fails, so it opens its files itself).
///
/// Reads only what has arrived ([`bytes_waiting`]), so the thread never sits
/// in a read that only the client could end.
#[cfg(windows)]
fn read_request(
    mut file: &std::fs::File,
    deadline: std::time::Duration,
) -> Result<Vec<u8>, Dropped> {
    use std::io::Read;
    let give_up = std::time::Instant::now() + deadline;
    let mut bytes = Vec::new();
    loop {
        // `None` once the client has closed its end and all it wrote has
        // been read (broken pipe), or when the pipe itself fails: either
        // way nothing more will come, so the request is what was read.
        let waiting = bytes_waiting(file);
        let room = usize::try_from(MAX_REQUEST).unwrap_or(usize::MAX) - bytes.len();
        let Some(available) = waiting.filter(|_| room > 0) else {
            return Ok(bytes);
        };
        if asks_for_answer(&bytes) {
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
    refuse: &dyn Fn() -> Option<Refusal>,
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
        let pipe = std::fs::File::from(current);
        let request = match read_request(&pipe, READ_DEADLINE) {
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
        if asks_for_answer(&request) && !answer_taken(&pipe, files.len(), refuse) {
            continue;
        }
        if !files.is_empty() {
            // The log thread may be gone (it could not start): the files
            // still open.
            let _ = tally.send(files.len());
            on_files(files);
        }
    }
}

/// Tells a waiting sender that its `files` files are taken, unless `refuse`
/// gives a reason not to. Whether they are: when they aren't, or the sender
/// has stopped waiting before it read the answer, the sender opens them
/// itself and this copy drops them, so they open once (#2080). Logs both.
#[cfg(windows)]
fn answer_taken(pipe: &std::fs::File, files: usize, refuse: &dyn Fn() -> Option<Refusal>) -> bool {
    match refuse() {
        Some(Refusal::Closing) => {
            native::log_markdown(&messages::open_with::refused_while_closing(files));
            return false;
        }
        Some(Refusal::NotResponding) => {
            native::log_markdown(&messages::open_with::refused_while_not_responding(
                files,
                MAIN_THREAD_WAIT.as_secs_f64(),
            ));
            return false;
        }
        None => {}
    }
    match heard_within(pipe, ANSWER_WAIT) {
        Ok(()) => true,
        Err(code) => {
            native::log_markdown(&messages::open_with::sender_stopped_waiting(files, code));
            false
        }
    }
}

/// Writes [`TAKEN`] to `pipe`'s client and waits up to `wait` for it to read
/// it, or gives the error code. A written answer only sits in the pipe's
/// buffer: a sender that gave up a moment before still has its end open, and
/// opens the files too, so the flush ([`flush_within`]) is what says it was
/// heard. On any failure the pipe is disconnected, which throws the unread
/// answer away: a sender that runs again only after `wait` (a PC under heavy
/// load) then finds its pipe broken and opens the files itself, rather than
/// read a `TAKEN` this copy has given up on (#2080's review). Only a read
/// landing in the same instant as the cancel at `wait` can still be heard
/// while this copy drops the files; closing that would take a second round
/// trip.
#[cfg(windows)]
fn heard_within(mut pipe: &std::fs::File, wait: std::time::Duration) -> Result<(), u32> {
    use std::io::Write;
    use std::os::windows::io::AsRawHandle;
    let heard = pipe
        .write_all(&[TAKEN])
        .map_err(|e| os_code(&e))
        .and_then(|()| flush_within(pipe, wait));
    if heard.is_err() {
        // Safety: a pipe handle `pipe` owns; nothing is read or written on
        // it afterwards.
        unsafe { DisconnectNamedPipe(pipe.as_raw_handle()) };
    }
    heard
}

/// Waits until the client of `pipe` has read all that was written to it, or
/// gives the error code: the client closed its end unread (broken pipe), or
/// `wait` ran out and the wait was cancelled (995). A sender reads or closes
/// within its own wait, so only a frozen sender meets the limit, which keeps
/// it from holding this thread, and every later sender, for ever.
#[cfg(windows)]
fn flush_within(pipe: &std::fs::File, wait: std::time::Duration) -> Result<(), u32> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Storage::FileSystem::FlushFileBuffers;
    use windows_sys::Win32::System::IO::CancelSynchronousIo;
    use windows_sys::Win32::System::Threading::{GetCurrentThreadId, OpenThread, THREAD_TERMINATE};
    // Safety: no pointers.
    let raw = unsafe { OpenThread(THREAD_TERMINATE, 0, GetCurrentThreadId()) };
    // Safety: a thread handle nothing else owns, when there is one.
    let this_thread = (!raw.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(raw) });
    let (done, finished) = std::sync::mpsc::channel::<()>();
    std::thread::scope(|scope| {
        if let Some(thread) = &this_thread {
            // Without the watch (no handle, or no thread) the flush is
            // unbounded, which only a frozen sender would notice.
            let _ = std::thread::Builder::new()
                .name("open-files-answer-watch".into())
                .spawn_scoped(scope, move || {
                    if finished.recv_timeout(wait)
                        == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                    {
                        // Safety: a thread handle this function owns.
                        unsafe { CancelSynchronousIo(thread.as_raw_handle()) };
                    }
                });
        }
        // Safety: a pipe handle `pipe` owns.
        let flushed = unsafe { FlushFileBuffers(pipe.as_raw_handle()) } != 0;
        // Safety: no pointers.
        let result = if flushed {
            Ok(())
        } else {
            Err(unsafe { GetLastError() })
        };
        // The watch may have gone (it could not start).
        let _ = done.send(());
        // The scope waits for the watch to end before this thread does any
        // other I/O it could cancel.
        result
    })
}

#[cfg(windows)]
const PIPE_ACCESS_DUPLEX: u32 = 0x3;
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
/// What making a pipe's first instance gives while another copy has the name.
#[cfg(windows)]
const ERROR_ACCESS_DENIED: u32 = 5;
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
    fn DisconnectNamedPipe(pipe: *mut std::ffi::c_void) -> i32;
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
#[path = "open_files_tests.rs"]
mod tests;
