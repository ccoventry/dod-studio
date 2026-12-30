//! Every cvar's value, for DoD Studio's setting values view (#478).
//!
//! ## Why
//!
//! Studio reads what the game's config files set (`native::game_config::cfg_scan`),
//! but a file only shows the lines written in it: not the defaults, not what a
//! bind, an `exec` or the console changed since. With the game open, the game
//! itself knows every value, so Studio asks it.
//!
//! ## How
//!
//! A background thread serves an outbound named pipe,
//! `\\.\pipe\dodstudio-hl-<pid>-cvars` ([`cvars_pipe_name`]), one instance
//! made once and reconnected after each client. Each client that connects is
//! one request: the thread raises [`WANTED`] and waits for the engine's
//! thread to answer. [`poll`], from `commands::poll`, walks the engine's cvar
//! list and hands the lines back over a channel, and only when it runs from
//! `HUD_Frame` on the engine's own thread: a cvar's value string is freed and
//! replaced whenever it is set, on that thread, so no other thread reads it.
//! Under the fallback timer thread (`HUD_Frame` never hooked) nothing is
//! read and Studio is told the game is busy. The pipe thread then writes
//! [`HELLO`], one line per cvar ([`wire_line`]) and an `end <count>` line, and
//! disconnects once the client has read it all. A frame that never comes (a
//! map loading) times the request out after [`ANSWER_WAIT`]; the client then
//! gets [`BUSY`] instead. A client that stops reading is cut off after
//! [`CLIENT_WAIT`].
//!
//! The list head is `cl_enginefunc_t` slot 101 (`pfnGetFirstCvarPtr`), and each
//! node is the SDK's `cvar_t`: no per-build offset.
//! `tools/verify_cmd_list_slots.py` checks the slot and the layout against
//! both `hw.dll`s and build 7561's.
//!
//! Reading changes nothing in the game: nothing is drawn, played or set.
//! A password-like cvar ([`is_secret_name`]) and one the game flags
//! `FCVAR_PROTECTED` or `FCVAR_PRIVILEGED` (`rcon_password`) goes on the wire
//! without its value, flagged `FCVAR_PROTECTED`. The pipe refuses remote
//! clients, and its DACL lets only the game's own user and SYSTEM open it
//! (`pipe_security`). Off with `GOLDSRC_HOOKS_REMOTE=0`, like the command
//! pipe: both are Studio talking to the game.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(
        dead_code,
        reason = "the pipe itself is 32-bit only; a host build compiles the rest for the tests"
    )
)]

use std::ffi::{CStr, c_char};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use crate::engine::{self, ClEngineFuncsPartial};

/// `cl_enginefunc_t` slot, from the public SDK's `APIProxy.h`: the one before
/// `cmd_list`'s `pfnGetFirstCmdFunctionHandle`.
const SLOT_GET_FIRST_CVAR_PTR: usize = 101;

/// The list is several hundred cvars; this many nodes stops a corrupted or
/// looping one.
const MAX_CVARS: usize = 8192;

/// `cvardef.h`'s `FCVAR_PROTECTED`: sent on every cvar whose value is held back.
const FCVAR_PROTECTED: i32 = 1 << 5;
/// `cvardef.h`'s `FCVAR_PRIVILEGED`, which `rcon_password` carries.
const FCVAR_PRIVILEGED: i32 = 1 << 10;

/// The first line of every answer.
pub const HELLO: &str = "dodstudio-hooks cvars 1";
/// Sent after [`HELLO`] when the engine's thread didn't answer in time.
pub const BUSY: &str = "busy";
/// How long the pipe thread waits for a frame to read the list.
const ANSWER_WAIT: Duration = Duration::from_secs(3);
/// How long a client has to read a whole answer before it is cut off.
const CLIENT_WAIT: Duration = Duration::from_secs(5);
/// The least time between two "sent" lines in the hook log.
const LOG_EVERY: Duration = Duration::from_secs(30);

/// The request the engine's thread should answer next; 0 for none.
static WANTED: AtomicU32 = AtomicU32::new(0);
/// Where the engine's thread sends an answer: the request it answers and the
/// wire lines.
static ANSWERS: OnceLock<Sender<(u32, Vec<String>)>> = OnceLock::new();

/// A node of the engine's cvar list, the SDK's `cvar_t`.
#[repr(C)]
struct Cvar {
    name: *const c_char,
    string: *const c_char,
    flags: i32,
    value: f32,
    next: *mut Cvar,
}

type GetFirstCvarFn = unsafe extern "C" fn() -> *mut Cvar;

/// Where Studio asks for the values: named after the process, beside the
/// inbound `\\.\pipe\dodstudio-hl-<pid>`.
pub fn cvars_pipe_name(pid: u32) -> String {
    format!(r"\\.\pipe\dodstudio-hl-{pid}-cvars")
}

/// Whether a cvar is a password by its name: one holding `password`,
/// `passwd`, `rcon` or `secret`, or with `pw`, `pwd`, `pass`, `key` or `token`
/// as one of its `_`-separated words (`_pw`, `cl_pass2`). The game flags only
/// some of them, so the name decides too, and it errs towards hiding. Must
/// match `native`'s `values_view::is_secret_name`; both are tested on
/// `test-fixtures/secret_cvar_names.txt`.
pub fn is_secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["password", "passwd", "rcon", "secret"]
        .iter()
        .any(|part| name.contains(part))
        || name.split('_').any(|word| {
            let word = word.trim_end_matches(|c: char| c.is_ascii_digit());
            ["pw", "pwd", "pass", "key", "token"].contains(&word)
        })
}

/// One cvar on the wire: `name<TAB>flags<TAB>value`. A name holding
/// whitespace or a control character is not a cvar anyone could type, and is
/// left out; a value's control characters become spaces, so one cvar is
/// always one line. A secret's value is left empty and its flags carry
/// `FCVAR_PROTECTED`.
pub fn wire_line(name: &str, flags: i32, value: &str) -> Option<String> {
    if name.is_empty() || name.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    if flags & (FCVAR_PROTECTED | FCVAR_PRIVILEGED) != 0 || is_secret_name(name) {
        return Some(format!("{name}\t{}\t", flags | FCVAR_PROTECTED));
    }
    let value: String = value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    Some(format!("{name}\t{flags}\t{value}"))
}

/// The wire lines of the list starting at `first`, at most [`MAX_CVARS`]
/// nodes (named or not) followed.
///
/// # Safety
/// `first` is null or the head of a list of live `cvar_t`s whose strings are
/// null or NUL-terminated, read on the thread that changes them.
unsafe fn lines_from(first: *const Cvar) -> Vec<String> {
    let text = |p: *const c_char| {
        // Safety: the caller's promise.
        (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy())
    };
    let mut lines = Vec::new();
    let mut node = first;
    let mut visited = 0;
    while !node.is_null() && visited < MAX_CVARS {
        visited += 1;
        // Safety: the caller's promise.
        let cvar = unsafe { &*node };
        if let Some(name) = text(cvar.name) {
            let value = text(cvar.string).unwrap_or_default();
            if let Some(line) = wire_line(&name, cvar.flags, &value) {
                lines.push(line);
            }
        }
        node = cvar.next;
    }
    lines
}

/// Every cvar the engine has, as wire lines, in the list's order. `None`
/// before the engine's function table is captured.
fn read_all() -> Option<Vec<String>> {
    let engfuncs = engine::engfuncs()?;
    // Safety: slot 101 of the engine's own table, checked in both builds by
    // tools/verify_cmd_list_slots.py.
    let first = unsafe {
        let slot =
            *(engfuncs as *const ClEngineFuncsPartial as *const usize).add(SLOT_GET_FIRST_CVAR_PTR);
        if slot == 0 {
            return None;
        }
        let get_first: GetFirstCvarFn = std::mem::transmute(slot);
        get_first()
    };
    // Safety: the engine's own list, read from `poll` on its thread only.
    Some(unsafe { lines_from(first) })
}

/// The request to answer now, taken from `wanted`, if one waits and this runs
/// on the engine's thread. Off it, the request stays for the pipe thread to
/// time out and answer [`BUSY`].
fn take_request(wanted: &AtomicU32, on_engine_thread: impl FnOnce() -> bool) -> Option<u32> {
    if wanted.load(Ordering::Relaxed) == 0 || !on_engine_thread() {
        return None;
    }
    Some(wanted.swap(0, Ordering::AcqRel)).filter(|&id| id != 0)
}

/// Answers Studio's request, if one waits. From `commands::poll`; one atomic
/// load when nothing is asked, and nothing read off the engine's thread.
pub fn poll() {
    let Some(id) = take_request(&WANTED, engine::on_engine_thread) else {
        return;
    };
    let Some(answers) = ANSWERS.get() else {
        return;
    };
    let lines = read_all().unwrap_or_default();
    let _ = answers.send((id, lines));
}

/// Starts the pipe thread. Only the first call does anything.
pub fn start() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    if !crate::remote::ENABLED.load(Ordering::Relaxed) {
        // Safety: plain logging.
        unsafe {
            crate::debug::report(
                "cvars: off (GOLDSRC_HOOKS_REMOTE=0); Studio lists values from the config files",
            )
        };
        return;
    }
    let (sender, receiver) = channel();
    if ANSWERS.set(sender).is_err() {
        return;
    }
    #[cfg(target_arch = "x86")]
    {
        let serving = match crate::threads::spawn("ds_cvars_pipe", move || server::serve(receiver))
        {
            Ok(serving) => serving,
            Err(e) => {
                unsafe {
                    crate::debug::report(&format!(
                        "cvars: the pipe thread did not start ({e}); Studio lists values from the config files"
                    ))
                };
                return;
            }
        };
        let watching = crate::threads::spawn("ds_cvars_watch", move || server::watch(serving));
        if let Err(e) = watching {
            unsafe {
                crate::debug::report(&format!(
                    "cvars: the watch thread did not start ({e}); a client that stops reading is not cut off"
                ))
            };
        }
    }
    #[cfg(not(target_arch = "x86"))]
    drop(receiver);
}

/// The answer to request `id`: the lines the engine's thread sent for it,
/// skipping any late answer to an earlier request, or `None` when none came
/// within `wait`.
fn answer_for(
    receiver: &std::sync::mpsc::Receiver<(u32, Vec<String>)>,
    id: u32,
    wait: Duration,
) -> Option<Vec<String>> {
    let deadline = std::time::Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match receiver.recv_timeout(left) {
            Ok((answered, lines)) if answered == id => return Some(lines),
            Ok(_) => continue,
            Err(_) => return None,
        }
    }
}

/// When to write the "sent" line: the first answer, then at most one per
/// [`LOG_EVERY`], saying how many went unlogged in between.
#[derive(Default)]
struct SentLog {
    last: Option<std::time::Instant>,
    quiet: u32,
}

impl SentLog {
    /// The line to log for an answer of `count` cvars sent `now`, if any.
    fn line(&mut self, count: usize, now: std::time::Instant) -> Option<String> {
        if self
            .last
            .is_some_and(|last| now.duration_since(last) < LOG_EVERY)
        {
            self.quiet += 1;
            return None;
        }
        let line = match self.quiet {
            0 => format!("cvars: sent Studio {count} cvar value(s)"),
            quiet => format!(
                "cvars: sent Studio {count} cvar value(s) ({quiet} more answer(s) since the last line)"
            ),
        };
        self.last = Some(now);
        self.quiet = 0;
        Some(line)
    }
}

/// The whole answer to one request.
fn reply_text(lines: Option<&[String]>) -> String {
    let Some(lines) = lines else {
        return format!("{HELLO}\n{BUSY}\n");
    };
    let mut text = String::with_capacity(32 * (lines.len() + 2));
    text.push_str(HELLO);
    text.push('\n');
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(&format!("end {}\n", lines.len()));
    text
}

#[cfg(target_arch = "x86")]
mod server {
    use std::os::windows::io::AsRawHandle;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc::Receiver;
    use std::time::Instant;

    use windows_sys::Win32::Foundation::{
        ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FlushFileBuffers, PIPE_ACCESS_OUTBOUND, WriteFile,
    };
    use windows_sys::Win32::System::IO::CancelSynchronousIo;
    use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, DisconnectNamedPipe};
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;

    use super::{
        ANSWER_WAIT, CLIENT_WAIT, SentLog, WANTED, answer_for, cvars_pipe_name, reply_text,
    };

    /// When the client being answered must have read it all, in ms after
    /// [`epoch`]; 0 while no answer is being sent.
    static CUT_OFF_AT: AtomicU64 = AtomicU64::new(0);

    fn epoch() -> Instant {
        static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        *EPOCH.get_or_init(Instant::now)
    }

    fn now_ms() -> u64 {
        epoch().elapsed().as_millis() as u64
    }

    fn write_all(pipe: HANDLE, text: &str) -> bool {
        let mut rest = text.as_bytes();
        while !rest.is_empty() {
            let mut written = 0u32;
            // Safety: writing a local buffer to our own handle.
            let ok = unsafe {
                WriteFile(
                    pipe,
                    rest.as_ptr(),
                    rest.len().min(u32::MAX as usize) as u32,
                    &mut written,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 || written == 0 {
                return false;
            }
            rest = &rest[written as usize..];
        }
        true
    }

    /// Cuts off a client that stops reading: cancels the pipe thread's
    /// blocked write or flush once [`CUT_OFF_AT`] passes. Ends with it.
    pub fn watch(serving: std::thread::JoinHandle<()>) {
        while !serving.is_finished() {
            std::thread::sleep(std::time::Duration::from_millis(250));
            let cut_off = CUT_OFF_AT.load(Ordering::Acquire);
            if cut_off != 0 && now_ms() > cut_off {
                // Safety: the JoinHandle keeps the thread's handle open.
                unsafe { CancelSynchronousIo(serving.as_raw_handle() as HANDLE) };
            }
        }
    }

    /// Makes the pipe `name`, open to `security`'s accounts on this PC only.
    /// `INVALID_HANDLE_VALUE` when it can't, or when anything else made the
    /// name first: then nothing is served rather than shared
    /// ([`crate::pipe_server::make_one_instance`]).
    pub(super) fn make_pipe(name: &str, security: &crate::pipe_security::OwnerOnly) -> HANDLE {
        crate::pipe_server::make_one_instance(&crate::pipe_server::OneInstance {
            name,
            access: PIPE_ACCESS_OUTBOUND,
            out_buffer_bytes: 64 * 1024,
            in_buffer_bytes: 0,
            security: Some(security),
        })
    }

    /// One client at a time, one request per connection, on one pipe
    /// instance that stays for the game's life.
    pub fn serve(answers: Receiver<(u32, Vec<String>)>) {
        let name = cvars_pipe_name(unsafe { GetCurrentProcessId() });
        let Some(security) = crate::pipe_security::OwnerOnly::new() else {
            unsafe {
                crate::debug::report(&format!(
                    "cvars: could not limit {name} to this user (error {}); not served, Studio lists values from the config files",
                    GetLastError()
                ))
            };
            return;
        };
        let pipe = make_pipe(&name, &security);
        if pipe == INVALID_HANDLE_VALUE {
            unsafe {
                crate::debug::report(&format!(
                    "cvars: could not create {name} (error {}); Studio lists values from the config files",
                    GetLastError()
                ))
            };
            return;
        }
        unsafe { crate::debug::report(&format!("cvars: serving {name}, this user only (#478)")) };
        let mut next_id: u32 = 0;
        let mut sent_log = SentLog::default();
        loop {
            // Safety: our own handle; blocks until a reader opens the pipe.
            let connected = unsafe {
                ConnectNamedPipe(pipe, std::ptr::null_mut()) != 0
                    || GetLastError() == ERROR_PIPE_CONNECTED
            };
            if connected {
                next_id = next_id.wrapping_add(1).max(1);
                WANTED.store(next_id, Ordering::Release);
                let lines = answer_for(&answers, next_id, ANSWER_WAIT);
                match &lines {
                    Some(lines) => {
                        if let Some(line) = sent_log.line(lines.len(), Instant::now()) {
                            unsafe { crate::debug::report(&line) };
                        }
                    }
                    None => {
                        // A late answer must not wait for the next request.
                        WANTED.store(0, Ordering::Release);
                        unsafe {
                            crate::debug::report(&format!(
                                "cvars: no frame ran on the game's thread within {} s; told Studio the game is busy",
                                ANSWER_WAIT.as_secs()
                            ))
                        };
                    }
                }
                let reply = reply_text(lines.as_deref());
                CUT_OFF_AT.store(now_ms() + CLIENT_WAIT.as_millis() as u64, Ordering::Release);
                // Safety: our own handle. The flush waits until the client
                // has read everything, so the disconnect below drops nothing.
                unsafe {
                    if write_all(pipe, &reply) {
                        FlushFileBuffers(pipe);
                    }
                }
                CUT_OFF_AT.store(0, Ordering::Release);
            } else {
                // A client that left before it was seen; don't spin.
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            // Safety: our own handle; frees the instance for the next client.
            unsafe { DisconnectNamedPipe(pipe) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    /// Studio builds the same name (`native::sys::game_cvars::cvars_pipe_name`).
    #[test]
    fn the_cvars_pipe_is_named_after_the_process() {
        assert_eq!(cvars_pipe_name(4242), r"\\.\pipe\dodstudio-hl-4242-cvars");
    }

    #[test]
    fn a_cvar_is_one_tab_separated_line() {
        assert_eq!(
            wire_line("r_decals", 1, "4096").as_deref(),
            Some("r_decals\t1\t4096")
        );
        assert_eq!(
            wire_line("name", 3, "a\tb\nc").as_deref(),
            Some("name\t3\ta b c")
        );
        assert_eq!(wire_line("cl_x", 0, "").as_deref(), Some("cl_x\t0\t"));
    }

    #[test]
    fn a_secret_value_is_never_sent() {
        assert_eq!(
            wire_line("sv_flagged", FCVAR_PROTECTED, "hunter2").as_deref(),
            Some("sv_flagged\t32\t")
        );
        // The game's own `password` is flagged only FCVAR_USERINFO (2), and
        // `rcon_password` FCVAR_PRIVILEGED: both by name too.
        assert_eq!(
            wire_line("password", 2, "hunter2").as_deref(),
            Some("password\t34\t")
        );
        assert_eq!(
            wire_line("rcon_password", FCVAR_PRIVILEGED, "s3cret").as_deref(),
            Some("rcon_password\t1056\t")
        );
        assert_eq!(
            wire_line("cl_privileged", FCVAR_PRIVILEGED, "x").as_deref(),
            Some("cl_privileged\t1056\t")
        );
    }

    /// `native`'s copy of the rule is tested on the same list.
    #[test]
    fn secret_names_are_hidden_and_ordinary_ones_are_not() {
        let list = include_str!("../../test-fixtures/secret_cvar_names.txt");
        let mut seen = [0, 0];
        for line in list.lines().filter(|l| !l.starts_with('#')) {
            let (verdict, name) = line.split_once(' ').expect("a verdict and a name");
            let hide = verdict == "hide";
            assert_eq!(is_secret_name(name), hide, "{line}");
            seen[usize::from(hide)] += 1;
        }
        assert!(seen[0] > 5 && seen[1] > 10, "{seen:?}");
    }

    /// The engine can hold a value no console line could quote.
    #[test]
    fn a_double_quote_in_a_value_stays_on_its_line() {
        assert_eq!(
            wire_line("name", 0, "a\"b").as_deref(),
            Some("name\t0\ta\"b")
        );
    }

    #[test]
    fn a_name_nobody_could_type_is_left_out() {
        assert_eq!(wire_line("", 0, "1"), None);
        assert_eq!(wire_line("a b", 0, "1"), None);
        assert_eq!(wire_line("a\tb", 0, "1"), None);
    }

    /// Hand-built `cvar_t` nodes, linked in order. The Vec is never grown
    /// after, so the links stay valid.
    fn nodes(cvars: &[(Option<&CString>, Option<&CString>, i32)]) -> Vec<Cvar> {
        let mut nodes: Vec<Cvar> = cvars
            .iter()
            .map(|(name, value, flags)| Cvar {
                name: name.map_or(std::ptr::null(), |n| n.as_ptr()),
                string: value.map_or(std::ptr::null(), |v| v.as_ptr()),
                flags: *flags,
                value: 0.0,
                next: std::ptr::null_mut(),
            })
            .collect();
        let base = nodes.as_mut_ptr();
        for i in 1..nodes.len() {
            // Safety: both indexes are in the Vec.
            unsafe { (*base.add(i - 1)).next = base.add(i) };
        }
        nodes
    }

    #[test]
    fn the_walk_lists_each_readable_node_and_skips_the_rest() {
        let (fps, v100, pw, secret, spaced, none) = (
            CString::new("fps_max").unwrap(),
            CString::new("100").unwrap(),
            CString::new("password").unwrap(),
            CString::new("hunter2").unwrap(),
            CString::new("a b").unwrap(),
            CString::new("cl_none").unwrap(),
        );
        let list = nodes(&[
            (Some(&fps), Some(&v100), 0),
            (None, Some(&v100), 0),
            (Some(&none), None, 0),
            (Some(&pw), Some(&secret), 0),
            (Some(&spaced), Some(&v100), 0),
            (Some(&fps), Some(&v100), FCVAR_PROTECTED),
        ]);
        // Safety: a whole list of live nodes and strings.
        let lines = unsafe { lines_from(&list[0]) };
        assert_eq!(
            lines,
            [
                "fps_max\t0\t100",
                "cl_none\t0\t",
                "password\t32\t",
                "fps_max\t32\t"
            ]
        );
        // Safety: an empty list.
        assert!(unsafe { lines_from(std::ptr::null()) }.is_empty());
    }

    #[test]
    fn a_list_that_loops_stops_at_the_node_limit() {
        let name = CString::new("loop").unwrap();
        let mut list = nodes(&[(Some(&name), Some(&name), 0)]);
        let itself: *mut Cvar = &mut list[0];
        list[0].next = itself;
        // Safety: one live node that points at itself.
        let lines = unsafe { lines_from(itself) };
        assert_eq!(lines.len(), MAX_CVARS);
    }

    #[test]
    fn the_list_is_read_only_on_the_engines_thread() {
        let wanted = AtomicU32::new(7);
        // The fallback timer thread: nothing taken, the request stays.
        assert_eq!(take_request(&wanted, || false), None);
        assert_eq!(wanted.load(Ordering::Relaxed), 7);
        // HUD_Frame: taken once.
        assert_eq!(take_request(&wanted, || true), Some(7));
        // Nothing asked: the thread isn't even looked at.
        assert_eq!(take_request(&wanted, || unreachable!()), None);
    }

    #[test]
    fn a_reply_is_hello_lines_and_a_count_or_busy() {
        let lines = vec!["a\t0\t1".to_string(), "b\t0\t2".to_string()];
        assert_eq!(
            reply_text(Some(&lines)),
            format!("{HELLO}\na\t0\t1\nb\t0\t2\nend 2\n")
        );
        assert_eq!(reply_text(None), format!("{HELLO}\n{BUSY}\n"));
    }

    #[test]
    fn the_sent_line_is_logged_at_most_once_per_interval() {
        let mut log = SentLog::default();
        let start = std::time::Instant::now();
        assert!(log.line(600, start).is_some());
        assert!(log.line(600, start + Duration::from_secs(1)).is_none());
        assert!(log.line(600, start + Duration::from_secs(2)).is_none());
        let later = log.line(600, start + LOG_EVERY + Duration::from_secs(1));
        assert!(later.is_some_and(|l| l.contains("2 more")));
    }

    /// A name something else made first is not shared.
    #[cfg(target_arch = "x86")]
    #[test]
    fn a_pipe_name_already_taken_is_not_served() {
        use crate::pipe_security::{OwnerOnly, testing::wide};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_OUTBOUND;
        use windows_sys::Win32::System::Pipes::{CreateNamedPipeW, PIPE_UNLIMITED_INSTANCES};

        let security = OwnerOnly::new().expect("a descriptor");
        let name = format!(r"\\.\pipe\dodstudio-taken-{}", std::process::id());
        // Safety: a NUL-terminated name and handles this test owns. The first
        // maker leaves room for more instances, so only the flag refuses ours.
        unsafe {
            let squatter = CreateNamedPipeW(
                wide(&name).as_ptr(),
                PIPE_ACCESS_OUTBOUND,
                0,
                PIPE_UNLIMITED_INSTANCES,
                64,
                0,
                0,
                std::ptr::null(),
            );
            assert_ne!(squatter, INVALID_HANDLE_VALUE);
            assert_eq!(server::make_pipe(&name, &security), INVALID_HANDLE_VALUE);
            CloseHandle(squatter);
            // The control: with the name free, ours is made.
            let ours = server::make_pipe(&name, &security);
            assert_ne!(ours, INVALID_HANDLE_VALUE);
            CloseHandle(ours);
        }
    }

    /// Clients come and go while another process tries all along to make
    /// the pipe's name (#2265): the name is never free for it, and every
    /// client still gets its answer. The squatter ends at least one try in
    /// each client's turn, between one client leaving and the next opening
    /// the pipe, around the time the server frees its instance; it tries all
    /// along, so it also tries while the instance is free if scheduling lets
    /// it. In a process of its own, where the real name and the waiting
    /// request are its alone. 32-bit only, like the server.
    #[cfg(target_arch = "x86")]
    #[test]
    fn the_name_stays_held_between_clients() {
        crate::own_process::in_own_process(
            "cvar_list::tests::the_name_stays_held_between_clients",
            clients_come_and_go_while_a_squatter_tries,
        );
    }

    #[cfg(target_arch = "x86")]
    fn clients_come_and_go_while_a_squatter_tries() {
        use std::io::BufRead;
        use std::time::Instant;
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_OUTBOUND;
        const CLIENTS: usize = 200;
        const WAIT: Duration = Duration::from_secs(5);
        let (answers, receiver) = channel();
        std::thread::spawn(move || server::serve(receiver));
        let name = cvars_pipe_name(std::process::id());
        // One client: opens the pipe, answers its request as the engine's
        // thread does, and reads the whole answer.
        let ask = |client: usize| -> Vec<String> {
            let started = Instant::now();
            let pipe = loop {
                match std::fs::OpenOptions::new().read(true).open(&name) {
                    Ok(pipe) => break pipe,
                    Err(_) if started.elapsed() < WAIT => {
                        std::thread::sleep(Duration::from_millis(1))
                    }
                    Err(e) => panic!("could not open {name} within {WAIT:?}: {e}"),
                }
            };
            let id = loop {
                if let Some(id) = take_request(&WANTED, || true) {
                    break id;
                }
                assert!(
                    started.elapsed() < WAIT,
                    "client {client}: no request came from the pipe's thread"
                );
                std::thread::sleep(Duration::from_millis(1));
            };
            answers
                .send((id, vec![format!("client\t0\t{client}")]))
                .unwrap();
            std::io::BufReader::new(pipe)
                .lines()
                .take(3)
                .map_while(Result::ok)
                .collect()
        };
        let answer = |client: usize| {
            [
                HELLO.to_string(),
                format!("client\t0\t{client}"),
                "end 1".to_string(),
            ]
        };
        assert_eq!(ask(0), answer(0));
        let squatter = crate::pipe_squatter::Spinner::start(&name, PIPE_ACCESS_OUTBOUND);
        for client in 1..=CLIENTS {
            assert_eq!(
                ask(client),
                answer(client),
                "client {client}; the squatter made the name: {}",
                squatter.got_in()
            );
            squatter.wait_for_a_try();
        }
        match squatter.stop() {
            // A guard on the counter: a squatter that stops trying fails in
            // `wait_for_a_try` above, so this holds whenever it is reached.
            Ok(tries) => assert!(
                tries > CLIENTS as u64,
                "only {tries} tries for {CLIENTS} turns: the waits above should have stopped this"
            ),
            Err(tries) => panic!("the squatter made the name between clients ({tries} tries)"),
        }
    }

    /// A client that comes over the network is refused. This PC is one to
    /// itself when the pipe is named by its address, where Windows' file
    /// sharing runs; the control says whether it does. CI must run it: a
    /// skip there would leave the rule untested with nobody told.
    #[cfg(target_arch = "x86")]
    #[test]
    fn a_client_over_the_network_is_refused() {
        use crate::pipe_security::{OwnerOnly, testing};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_OUTBOUND;
        use windows_sys::Win32::System::Pipes::CreateNamedPipeW;

        let security = OwnerOnly::new().expect("a descriptor");
        let pid = std::process::id();
        let local = |tag: &str| format!(r"\\.\pipe\dodstudio-remote-{pid}-{tag}");
        let remote = |tag: &str| format!(r"\\127.0.0.1\pipe\dodstudio-remote-{pid}-{tag}");
        // Safety: NUL-terminated names and handles this test owns.
        unsafe {
            // The control: the same access list, without the flag.
            let control = CreateNamedPipeW(
                testing::wide(&local("control")).as_ptr(),
                PIPE_ACCESS_OUTBOUND,
                0,
                1,
                64,
                0,
                0,
                security.attributes(),
            );
            assert_ne!(control, INVALID_HANDLE_VALUE);
            let reachable = testing::open_error(&remote("control"));
            CloseHandle(control);
            if reachable != 0 {
                assert!(
                    std::env::var_os("GITHUB_ACTIONS").is_none(),
                    "CI can't reach its own pipes by address (error {reachable})"
                );
                eprintln!("skipped: no pipes by address on this PC (error {reachable})");
                return;
            }
            let ours = server::make_pipe(&local("ours"), &security);
            assert_ne!(ours, INVALID_HANDLE_VALUE);
            let error = testing::open_error(&remote("ours"));
            CloseHandle(ours);
            assert_eq!(error, testing::ERROR_ACCESS_DENIED);
        }
    }

    /// The real pipe, end to end: two requests in a row each get a whole
    /// answer, read by the "engine" thread (no engine here, so no cvars), and
    /// only this user and SYSTEM are let in. One test, as the pipe is named
    /// after the process. 32-bit only, like the server.
    #[cfg(target_arch = "x86")]
    #[test]
    fn each_request_gets_a_whole_answer() {
        use crate::pipe_security::testing;
        use std::io::Read;
        use std::os::windows::io::AsRawHandle;
        crate::remote::ENABLED.store(true, Ordering::Relaxed);
        start();
        std::thread::spawn(|| {
            loop {
                if let Some(id) = take_request(&WANTED, || true)
                    && let Some(answers) = ANSWERS.get()
                {
                    let _ = answers.send((id, Vec::new()));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let name = cvars_pipe_name(std::process::id());
        for _ in 0..2 {
            let started = std::time::Instant::now();
            let mut pipe = loop {
                match std::fs::OpenOptions::new().read(true).open(&name) {
                    Ok(pipe) => break pipe,
                    Err(_) if started.elapsed() < Duration::from_secs(5) => {
                        std::thread::sleep(Duration::from_millis(20))
                    }
                    Err(e) => panic!("could not open {name}: {e}"),
                }
            };
            let entries = testing::entries_of_handle(pipe.as_raw_handle());
            assert_eq!(entries.map(|e| e.len()), Some(2), "the user and SYSTEM");
            // The server disconnects once the answer is read: the read
            // after it ends in an error, as Studio's reader expects.
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            assert_eq!(String::from_utf8_lossy(&bytes), format!("{HELLO}\nend 0\n"));
        }
        // Another identity is refused, waiting out the moment between clients.
        const ERROR_PIPE_BUSY: u32 = 231;
        let started = std::time::Instant::now();
        let refused = loop {
            match testing::open_error_as_anonymous(&name) {
                ERROR_PIPE_BUSY if started.elapsed() < Duration::from_secs(5) => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                error => break error,
            }
        };
        assert_eq!(refused, testing::ERROR_ACCESS_DENIED);
    }

    #[test]
    fn a_late_answer_to_an_old_request_is_skipped() {
        let (sender, receiver) = channel();
        sender.send((1, vec!["old".to_string()])).unwrap();
        sender.send((2, vec!["new".to_string()])).unwrap();
        assert_eq!(
            answer_for(&receiver, 2, Duration::from_millis(50)),
            Some(vec!["new".to_string()])
        );
        assert_eq!(answer_for(&receiver, 3, Duration::from_millis(20)), None);
    }
}
