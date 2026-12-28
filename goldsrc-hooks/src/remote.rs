//! Console commands from DoD Studio, while the game runs (issue #413).
//!
//! Studio already knows when the game is open; this lets it do something
//! about it, like sending the demo to the running game's `viewdemo` when
//! Launch Preview is clicked, instead of only saying the game is running.
//!
//! ## How
//!
//! A background thread serves a Windows named pipe named after this process,
//! [`pipe_name`] -- `\\.\pipe\dodstudio-hl-<pid>` -- so Studio, which finds the
//! running `hl.exe` by its process id, knows exactly which pipe to open. A
//! client writes newline-separated console commands and closes. Each line is
//! checked ([`commands_in`]) and queued; the engine's per-frame poll, on the
//! main thread, runs the queue through the engine's own `pfnClientCmd`. The
//! engine is not thread-safe, which is why the pipe thread only queues.
//!
//! ## Who can talk to it
//!
//! The pipe refuses remote clients (`PIPE_REJECT_REMOTE_CLIENTS`), and its
//! DACL lets only this user and SYSTEM open it, to write (`pipe_security`).
//! The default descriptor already kept other accounts from writing, but let
//! any of them open the pipe to read, which takes its one instance and keeps
//! Studio's commands out for as long as they hold it (#2161). No network port
//! is opened.
//!
//! Its one instance is made once and kept for the game's life, so no other
//! process can make the name between two clients; one that made it first is
//! not shared (`FILE_FLAG_FIRST_PIPE_INSTANCE`), and the hook then serves no
//! commands that session (#2265).
//!
//! It only exists in a game launched by Studio, the only way this DLL is
//! loaded. On by default; `GOLDSRC_HOOKS_REMOTE=0` turns it off.
//!
//! ## Not before the game is up
//!
//! The pipe opens, and the first frame runs, while the engine is still
//! starting: a `viewdemo` sent the moment the pipe accepted once crashed the
//! Anniversary `hw.dll` mid-start-up, calling a function pointer it had not
//! filled yet (#564). So commands wait in the queue until `GameUI.dll` has
//! been loaded for [`STARTUP_HOLD`] ([`StartupGate`]), then run as before.

#![cfg_attr(
    not(target_arch = "x86"),
    allow(dead_code, reason = "the pipe is 32-bit only")
)]

use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, channel};

/// Whether to open the pipe at all -- `GOLDSRC_HOOKS_REMOTE=0` turns it off.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

/// The longest command accepted, in bytes. The console's own line limit is
/// in this region, and anything longer is not something Studio sends.
const MAX_COMMAND: usize = 1024;
/// The most bytes read from one client connection.
const MAX_MESSAGE: usize = 64 * 1024;
/// The most commands run in one frame, so a burst can't stall a frame.
const PER_FRAME: usize = 32;
/// How long after `GameUI.dll` is loaded commands still wait (#564).
const STARTUP_HOLD: std::time::Duration = std::time::Duration::from_secs(1);

/// Whether the game is far enough into start-up to run commands: open once
/// `GameUI.dll` has been seen loaded for [`STARTUP_HOLD`], and open for good
/// after that.
#[derive(Debug, Default)]
pub struct StartupGate {
    gameui_seen: Option<std::time::Instant>,
    open: bool,
}

impl StartupGate {
    /// Whether commands may run now, given whether `GameUI.dll` is loaded.
    pub fn check(&mut self, gameui_loaded: bool, now: std::time::Instant) -> bool {
        if self.open {
            return true;
        }
        if !gameui_loaded {
            return false;
        }
        let seen = *self.gameui_seen.get_or_insert(now);
        self.open = now.duration_since(seen) >= STARTUP_HOLD;
        self.open
    }
}

static GATE: Mutex<StartupGate> = Mutex::new(StartupGate {
    gameui_seen: None,
    open: false,
});

fn gameui_loaded() -> bool {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleA;
    !unsafe { GetModuleHandleA(c"GameUI.dll".as_ptr() as *const u8) }.is_null()
}

/// Where Studio finds this game: named after the process, so two games (or
/// a stale pipe) can never be confused.
pub fn pipe_name(pid: u32) -> String {
    format!(r"\\.\pipe\dodstudio-hl-{pid}")
}

/// The commands in one client's message: one per line, blank lines skipped.
/// A line that is too long or carries control characters is dropped rather
/// than truncated, since half a command is worse than none.
pub fn commands_in(message: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(message)
        .split('\n')
        .map(|line| line.trim_end_matches('\r').trim())
        .filter(|line| {
            !line.is_empty()
                && line.len() <= MAX_COMMAND
                && !line.chars().any(|c| c.is_control() && c != '\t')
        })
        .map(str::to_string)
        .collect()
}

/// The hook log's line for a command Studio ran: a password's value is
/// hidden (#1955).
fn ran_line(command: &str) -> String {
    format!(
        "remote: Studio ran \"{}\"",
        crate::command_mask::masked(command).escape_debug()
    )
}

/// The queue's receiving end, read only by the main thread. `try_lock` there
/// never waits: nothing else ever takes this lock.
static QUEUE: Mutex<Option<Receiver<String>>> = Mutex::new(None);

#[cfg(target_arch = "x86")]
mod server {
    use std::ffi::CString;
    use std::sync::mpsc::Sender;

    use windows_sys::Win32::Foundation::{
        ERROR_NO_DATA, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_INBOUND, ReadFile};
    use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, DisconnectNamedPipe};
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;

    use super::*;

    /// The pipe's one instance, open to `security`'s accounts on this PC
    /// only, or `INVALID_HANDLE_VALUE`, also when anything else made the name
    /// first: then nothing is served rather than shared
    /// ([`crate::pipe_server::make_one_instance`]). A client can open it from
    /// here on, before [`next_message`] waits for one.
    pub(super) fn make_pipe(name: &str, security: &crate::pipe_security::OwnerOnly) -> HANDLE {
        crate::pipe_server::make_one_instance(&crate::pipe_server::OneInstance {
            name,
            access: PIPE_ACCESS_INBOUND,
            out_buffer_bytes: 0,
            in_buffer_bytes: 4096,
            security: Some(security),
        })
    }

    /// Waits for `pipe`'s client and reads until it lets go; empty when there
    /// was none. `ERROR_NO_DATA` is a client that wrote and let go before the
    /// wait began: its message is still there to read (#1989).
    pub(super) fn next_message(pipe: HANDLE) -> Vec<u8> {
        let mut message = Vec::new();
        // Safety: our own handle; blocks until a client opens the pipe.
        let connected = unsafe {
            ConnectNamedPipe(pipe, std::ptr::null_mut()) != 0
                || matches!(GetLastError(), ERROR_PIPE_CONNECTED | ERROR_NO_DATA)
        };
        if !connected {
            return message;
        }
        let mut buffer = [0u8; 4096];
        loop {
            let mut read = 0u32;
            // Safety: reading into a local buffer of the stated size.
            let ok = unsafe {
                ReadFile(
                    pipe,
                    buffer.as_mut_ptr(),
                    buffer.len() as u32,
                    &mut read,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 || read == 0 {
                break; // the client closed its end
            }
            message.extend_from_slice(&buffer[..read as usize]);
            if message.len() > MAX_MESSAGE {
                break;
            }
        }
        message
    }

    /// One client at a time: accept, read to the end, queue, repeat, on one
    /// pipe instance that stays for the game's life. Closing it between
    /// clients would leave the name free for another process to make, and
    /// the hook's next create would fail (#2265).
    pub(super) fn serve(sender: Sender<String>) {
        let name = pipe_name(unsafe { GetCurrentProcessId() });
        let Some(security) = crate::pipe_security::OwnerOnly::for_writers() else {
            unsafe {
                crate::debug::report(&format!(
                    "remote: could not limit {name} to this user (error {}); no commands from Studio this session",
                    GetLastError()
                ))
            };
            return;
        };
        unsafe {
            crate::debug::report(&format!(
                "remote: listening on {name}, this user only (#413)"
            ))
        };
        let pipe = make_pipe(&name, &security);
        if pipe == INVALID_HANDLE_VALUE {
            unsafe {
                crate::debug::report(&format!(
                    "remote: {}; no commands from Studio this session",
                    crate::pipe_server::not_made_line(&name, GetLastError())
                ))
            };
            return;
        }
        loop {
            for command in commands_in(&next_message(pipe)) {
                if sender.send(command).is_err() {
                    return;
                }
            }
            // Safety: our own handle; frees the instance for the next client.
            unsafe { DisconnectNamedPipe(pipe) };
        }
    }

    /// Runs one command on the main thread.
    pub(super) fn run(command: &str) {
        let Ok(line) = CString::new(format!("{command}\n")) else {
            return;
        };
        if crate::engine::client_cmd(&line) {
            unsafe { crate::debug::report(&super::ran_line(command)) };
        }
    }
}

/// Opens the pipe on a thread of its own, when the engine is ready to run
/// commands. Only the first call does anything: the engine-ready callback runs
/// again if `client.dll` is ever reloaded, and a second server could not
/// create the (single-instance) pipe the first one already holds.
pub fn start() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    if !ENABLED.load(std::sync::atomic::Ordering::Relaxed) {
        unsafe {
            crate::debug::report(
                "remote: off (GOLDSRC_HOOKS_REMOTE=0) -- Studio can't send commands (#413)",
            )
        };
        return;
    }
    let (sender, receiver) = channel();
    if let Ok(mut queue) = QUEUE.lock() {
        *queue = Some(receiver);
    }
    #[cfg(target_arch = "x86")]
    if let Err(e) = crate::threads::spawn("ds_remote_pipe", move || server::serve(sender)) {
        unsafe {
            crate::debug::report(&format!(
                "remote: the pipe thread did not start ({e}); no commands from Studio this session"
            ))
        };
    }
    #[cfg(not(target_arch = "x86"))]
    drop(sender);
}

/// Runs what Studio has sent, from `commands::poll` on the main thread.
pub fn poll() {
    {
        let Ok(mut gate) = GATE.try_lock() else {
            return;
        };
        let was_open = gate.open;
        if !gate.check(gameui_loaded(), std::time::Instant::now()) {
            return;
        }
        if !was_open {
            unsafe {
                crate::debug::report(
                    "remote: the game is up (GameUI loaded 1 s ago); running Studio's commands from here on (#564)",
                )
            };
        }
    }
    let Ok(queue) = QUEUE.try_lock() else {
        return;
    };
    let Some(receiver) = queue.as_ref() else {
        return;
    };
    // Lines run this frame are only queued: a stop among them hasn't ended
    // the review when the next one is read (#2129).
    let mut frame = crate::review_lock::StudioLines::default();
    for _ in 0..PER_FRAME {
        let Ok(command) = receiver.try_recv() else {
            return;
        };
        // Launch Preview or a seek during a review (#880): refused here, so
        // Studio hears about it, not only the console.
        if crate::review_lock::refuse_from_studio(&mut frame, &command) {
            continue;
        }
        #[cfg(target_arch = "x86")]
        server::run(&command);
        #[cfg(not(target_arch = "x86"))]
        drop(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Studio builds the same name (`native::sys::game_remote::pipe_name`);
    /// the two must agree to the character.
    #[test]
    fn the_pipe_is_named_after_the_process() {
        assert_eq!(pipe_name(4242), r"\\.\pipe\dodstudio-hl-4242");
    }

    #[test]
    fn commands_wait_until_gameui_has_been_loaded_a_while() {
        let start = std::time::Instant::now();
        let mut gate = StartupGate::default();
        assert!(!gate.check(false, start));
        assert!(!gate.check(true, start));
        assert!(!gate.check(true, start + std::time::Duration::from_millis(999)));
        assert!(gate.check(true, start + STARTUP_HOLD));
        // Open for good, whatever comes after.
        assert!(gate.check(false, start + STARTUP_HOLD * 2));
    }

    #[test]
    fn a_message_splits_into_commands() {
        assert_eq!(
            commands_in(b"viewdemo \"temp demos/a\"\r\n\n  ds_map_clear_decals  \necho a;echo b"),
            vec![
                "viewdemo \"temp demos/a\"",
                "ds_map_clear_decals",
                "echo a;echo b"
            ]
        );
    }

    #[test]
    fn the_log_line_for_a_password_command_hides_its_value() {
        assert_eq!(
            ran_line("echo a; rcon_password hunter2"),
            "remote: Studio ran \"echo a; rcon_password <hidden>\""
        );
        assert_eq!(ran_line("ds_hud 0"), "remote: Studio ran \"ds_hud 0\"");
    }

    #[test]
    fn bad_lines_are_dropped_not_cut() {
        let long = "x".repeat(MAX_COMMAND + 1);
        let message = format!("echo ok\n{long}\necho \u{7}bell\n");
        assert_eq!(commands_in(message.as_bytes()), vec!["echo ok"]);
    }

    /// The real pipe, with a client that has written and gone before the
    /// server waits for one (#1989). Studio's own write-only open gets
    /// through the pipe's access list (#2161). 32-bit only, like the server.
    #[cfg(target_arch = "x86")]
    #[test]
    fn a_client_that_left_before_the_wait_is_still_read() {
        use crate::pipe_security::{OwnerOnly, testing};
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        let security = OwnerOnly::for_writers().expect("a descriptor");
        let name = format!("{}-early-client-test", pipe_name(std::process::id()));
        let pipe = server::make_pipe(&name, &security);
        assert_ne!(pipe, INVALID_HANDLE_VALUE);
        let mut client = std::fs::OpenOptions::new().write(true).open(&name).unwrap();
        let entries = testing::entries_of_handle(client.as_raw_handle());
        assert_eq!(entries.map(|e| e.len()), Some(2), "the user and SYSTEM");
        std::io::Write::write_all(&mut client, b"echo a\necho b\n").unwrap();
        drop(client);
        assert_eq!(server::next_message(pipe), b"echo a\necho b\n");
        // Safety: the test's own handle, done with.
        unsafe { CloseHandle(pipe) };
    }

    /// Another account can't open the pipe at all, so it can't hold the one
    /// instance and keep Studio out; the default descriptor let it in to
    /// read (#2161). Asks only for `FILE_READ_ATTRIBUTES`, which the
    /// default grants everyone and an inbound pipe allows. 32-bit only, like
    /// the server.
    #[cfg(target_arch = "x86")]
    #[test]
    fn another_identity_cannot_take_the_pipe() {
        use crate::pipe_security::{OwnerOnly, testing};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{FILE_READ_ATTRIBUTES, PIPE_ACCESS_INBOUND};
        use windows_sys::Win32::System::Pipes::CreateNamedPipeW;

        let security = OwnerOnly::for_writers().expect("a descriptor");
        let name = format!("{}-other-identity-test", pipe_name(std::process::id()));
        let ours = server::make_pipe(&name, &security);
        assert_ne!(ours, INVALID_HANDLE_VALUE);
        let refused = testing::open_error_as_anonymous_for(&name, FILE_READ_ATTRIBUTES);
        // Safety: the test's own handle, done with.
        unsafe { CloseHandle(ours) };
        assert_eq!(refused, testing::ERROR_ACCESS_DENIED);

        // The control: the same open gets in on a pipe with the default
        // descriptor.
        let control_name = format!("{name}-control");
        // Safety: a NUL-terminated name and a handle this test owns.
        unsafe {
            let control = CreateNamedPipeW(
                testing::wide(&control_name).as_ptr(),
                PIPE_ACCESS_INBOUND,
                0,
                1,
                0,
                64,
                0,
                std::ptr::null(),
            );
            assert_ne!(control, INVALID_HANDLE_VALUE);
            let error = testing::open_error_as_anonymous_for(&control_name, FILE_READ_ATTRIBUTES);
            CloseHandle(control);
            assert_eq!(error, 0, "the default lets another identity in");
        }
    }

    /// A name something else made first is not shared (#2265). The
    /// squatter leaves room for more instances, so only our create's flag
    /// refuses it. 32-bit only, like the server.
    #[cfg(target_arch = "x86")]
    #[test]
    fn a_pipe_name_already_taken_is_not_served() {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_INBOUND;
        let security = crate::pipe_security::OwnerOnly::for_writers().expect("a descriptor");
        let name = format!("{}-taken-test", pipe_name(std::process::id()));
        let squatter =
            crate::pipe_squatter::take(&name, PIPE_ACCESS_INBOUND).expect("the name is free");
        assert_eq!(server::make_pipe(&name, &security), INVALID_HANDLE_VALUE);
        drop(squatter);
        // The control: with the name free, ours is made.
        let ours = server::make_pipe(&name, &security);
        assert_ne!(ours, INVALID_HANDLE_VALUE);
        // Safety: the test's own handle, done with.
        unsafe { CloseHandle(ours) };
    }

    /// Clients come and go while another process tries all along to make
    /// the pipe's name (#2265): the name is never free for it, and every
    /// client is still read. The squatter ends at least one try in each
    /// client's turn, between one client being read and the next opening the
    /// pipe, around the time the server frees its instance; it tries all
    /// along, so it also tries while the instance is free if scheduling lets
    /// it. In a process of its own, where the real name is its alone. 32-bit
    /// only, like the server.
    #[cfg(target_arch = "x86")]
    #[test]
    fn the_name_stays_held_between_clients() {
        crate::own_process::in_own_process(
            "remote::tests::the_name_stays_held_between_clients",
            clients_come_and_go_while_a_squatter_tries,
        );
    }

    #[cfg(target_arch = "x86")]
    fn clients_come_and_go_while_a_squatter_tries() {
        use std::time::{Duration, Instant};
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_INBOUND;
        const CLIENTS: usize = 200;
        let (sender, receiver) = channel();
        std::thread::spawn(move || server::serve(sender));
        let name = pipe_name(std::process::id());
        let send = |text: &str| {
            let started = Instant::now();
            loop {
                match std::fs::OpenOptions::new().write(true).open(&name) {
                    Ok(mut client) => {
                        std::io::Write::write_all(&mut client, text.as_bytes()).unwrap();
                        return;
                    }
                    Err(_) if started.elapsed() < Duration::from_secs(5) => {
                        std::thread::sleep(Duration::from_millis(1))
                    }
                    Err(e) => panic!("could not open {name} within 5 s: {e}"),
                }
            }
        };
        let wait = Duration::from_secs(5);
        send("echo 0\n");
        assert_eq!(receiver.recv_timeout(wait).as_deref(), Ok("echo 0"));
        let squatter = crate::pipe_squatter::Spinner::start(&name, PIPE_ACCESS_INBOUND);
        for client in 1..=CLIENTS {
            send(&format!("echo {client}\n"));
            assert_eq!(
                receiver.recv_timeout(wait).as_deref(),
                Ok(format!("echo {client}").as_str()),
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
}
