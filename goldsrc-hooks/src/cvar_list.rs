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
//! `\\.\pipe\dodstudio-hl-<pid>-cvars` ([`cvars_pipe_name`]). Each client that
//! connects is one request: the thread raises [`WANTED`] and waits for the
//! engine's thread to answer. [`poll`], from `commands::poll` on that thread,
//! walks the engine's cvar list and hands the lines back over a channel, so the
//! list is only ever read on the thread that changes it (a cvar's value string
//! is freed and replaced whenever it is set). The pipe thread then writes
//! [`HELLO`], one line per cvar ([`wire_line`]) and an `end <count>` line, and
//! closes the connection. A frame that never comes (a map loading) times the
//! request out after [`ANSWER_WAIT`]; the client then gets [`BUSY`] instead.
//!
//! The list head is `cl_enginefunc_t` slot 101 (`pfnGetFirstCvarPtr`), and each
//! node is the SDK's `cvar_t`: no per-build offset.
//! `tools/verify_cmd_list_slots.py` checks the slot and the layout against both
//! `hw.dll`s.
//!
//! Reading changes nothing in the game: nothing is drawn, played or set.
//! A cvar flagged `FCVAR_PROTECTED` (a password) is listed without its value.
//! Same access rules as the other pipes (`remote.rs`): no remote clients, the
//! default security descriptor. Off with `GOLDSRC_HOOKS_REMOTE=0`, like the
//! command pipe: both are Studio talking to the game.

// The pipe itself is 32-bit only; a host build compiles the rest for the tests.
#![cfg_attr(not(target_arch = "x86"), allow(dead_code))]

use std::ffi::{CStr, c_char};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use crate::engine::{self, ClEngineFuncsPartial};

/// `cl_enginefunc_t` slot, from the public SDK's `APIProxy.h`: the one before
/// `cmd_list`'s `pfnGetFirstCmdFunctionHandle`.
const SLOT_GET_FIRST_CVAR_PTR: usize = 101;

/// The list is several hundred cvars; this only stops a corrupted one looping.
const MAX_CVARS: usize = 8192;

/// `cvardef.h`'s `FCVAR_PROTECTED`: a password, whose value is not sent.
const FCVAR_PROTECTED: i32 = 1 << 5;

/// The first line of every answer.
pub const HELLO: &str = "dodstudio-hooks cvars 1";
/// Sent after [`HELLO`] when the engine's thread didn't answer in time.
pub const BUSY: &str = "busy";
/// How long the pipe thread waits for a frame to read the list.
const ANSWER_WAIT: Duration = Duration::from_secs(3);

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

/// One cvar on the wire: `name<TAB>flags<TAB>value`. A name holding
/// whitespace or a control character is not a cvar anyone could type, and is
/// left out; a value's control characters become spaces, so one cvar is
/// always one line. A protected cvar's value is left empty.
pub fn wire_line(name: &str, flags: i32, value: &str) -> Option<String> {
    if name.is_empty() || name.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let value: String = if flags & FCVAR_PROTECTED != 0 {
        String::new()
    } else {
        value
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    };
    Some(format!("{name}\t{flags}\t{value}"))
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
    let text = |p: *const c_char| {
        // Safety: a NUL-terminated string the engine owns; read on its thread.
        (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy())
    };
    let mut lines = Vec::new();
    let mut node = first;
    while !node.is_null() && lines.len() < MAX_CVARS {
        // Safety: a live node of the engine's list, read on the engine's
        // thread, which is the only one that changes it.
        let cvar = unsafe { &*node };
        if let Some(name) = text(cvar.name) {
            let value = text(cvar.string).unwrap_or_default();
            if let Some(line) = wire_line(&name, cvar.flags, &value) {
                lines.push(line);
            }
        }
        node = cvar.next;
    }
    Some(lines)
}

/// Answers Studio's request, if one waits. From `commands::poll`, on the
/// engine's thread; one atomic load when nothing is asked.
pub fn poll() {
    if WANTED.load(Ordering::Relaxed) == 0 {
        return;
    }
    let id = WANTED.swap(0, Ordering::AcqRel);
    if id == 0 {
        return;
    }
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
        return;
    }
    let (sender, receiver) = channel();
    if ANSWERS.set(sender).is_err() {
        return;
    }
    #[cfg(target_arch = "x86")]
    std::thread::spawn(move || server::serve(receiver));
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

#[cfg(target_arch = "x86")]
mod server {
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::Receiver;

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FlushFileBuffers, PIPE_ACCESS_OUTBOUND, WriteFile,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;

    use super::{ANSWER_WAIT, BUSY, HELLO, WANTED, answer_for, cvars_pipe_name};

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

    /// One client at a time, one request per connection.
    pub fn serve(answers: Receiver<(u32, Vec<String>)>) {
        let name = cvars_pipe_name(unsafe { GetCurrentProcessId() });
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        unsafe { crate::debug::report(&format!("cvars: serving {name} (#478)")) };
        let mut next_id: u32 = 0;
        loop {
            // Safety: a NUL-terminated name and plain flags; the default
            // security descriptor.
            let pipe = unsafe {
                CreateNamedPipeW(
                    wide.as_ptr(),
                    PIPE_ACCESS_OUTBOUND,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                    1,
                    64 * 1024,
                    0,
                    0,
                    std::ptr::null(),
                )
            };
            if pipe == INVALID_HANDLE_VALUE {
                unsafe {
                    crate::debug::report(&format!(
                        "cvars: could not create {name} (error {}); Studio lists values from the config files",
                        GetLastError()
                    ))
                };
                return;
            }
            // Safety: our own handle; blocks until a reader opens the pipe.
            let connected = unsafe {
                ConnectNamedPipe(pipe, std::ptr::null_mut()) != 0
                    || GetLastError() == ERROR_PIPE_CONNECTED
            };
            if connected {
                next_id = next_id.wrapping_add(1).max(1);
                WANTED.store(next_id, Ordering::Release);
                let reply = match answer_for(&answers, next_id, ANSWER_WAIT) {
                    Some(lines) => {
                        let count = lines.len();
                        let mut text = String::with_capacity(32 * (count + 2));
                        text.push_str(HELLO);
                        text.push('\n');
                        for line in &lines {
                            text.push_str(line);
                            text.push('\n');
                        }
                        text.push_str(&format!("end {count}\n"));
                        unsafe {
                            crate::debug::report(&format!(
                                "cvars: sent Studio {count} cvar value(s)"
                            ))
                        };
                        text
                    }
                    None => {
                        // A late answer must not wait for the next request.
                        WANTED.store(0, Ordering::Release);
                        unsafe {
                            crate::debug::report(
                                "cvars: no frame ran within 3 s; told Studio the game is busy",
                            )
                        };
                        format!("{HELLO}\n{BUSY}\n")
                    }
                };
                // Safety: our own handle. The flush waits until the reader
                // has read everything; then closing (not disconnecting,
                // which drops unread bytes and makes the reader's next read
                // an error) gives the reader the end of the answer.
                unsafe {
                    if write_all(pipe, &reply) {
                        FlushFileBuffers(pipe);
                        CloseHandle(pipe);
                        continue;
                    }
                }
            }
            // Safety: our own handle, done with.
            unsafe {
                DisconnectNamedPipe(pipe);
                CloseHandle(pipe);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Studio builds the same name (`native::sys::game_remote::cvars_pipe_name`).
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
    fn a_protected_value_is_never_sent() {
        assert_eq!(
            wire_line("password", FCVAR_PROTECTED, "hunter2").as_deref(),
            Some("password\t32\t")
        );
    }

    /// The real pipe, end to end: two requests in a row each get a whole
    /// answer, read by the "engine" thread's poll (no engine here, so no
    /// cvars). One test, as the pipe is named after the process. 32-bit only,
    /// like the server.
    #[cfg(target_arch = "x86")]
    #[test]
    fn each_request_gets_a_whole_answer() {
        use std::io::Read;
        crate::remote::ENABLED.store(true, Ordering::Relaxed);
        start();
        std::thread::spawn(|| {
            loop {
                poll();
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
            let mut text = String::new();
            pipe.read_to_string(&mut text).unwrap();
            assert_eq!(text, format!("{HELLO}\nend 0\n"));
        }
    }

    #[test]
    fn a_name_nobody_could_type_is_left_out() {
        assert_eq!(wire_line("", 0, "1"), None);
        assert_eq!(wire_line("a b", 0, "1"), None);
        assert_eq!(wire_line("a\tb", 0, "1"), None);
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
