//! Sending console commands to a game DoD Studio launched (issue #413).
//!
//! The hook DLL (`goldsrc-hooks/src/remote.rs`) serves a named pipe in every
//! game Studio starts, named after that `hl.exe`'s process id. Writing lines
//! to it runs them as console commands on the game's next frame. A game that
//! wasn't started by Studio has no pipe, and that is how the caller tells the
//! two apart. Any process can make those names first, so a pipe the game
//! doesn't serve is let go of unused (`game_pipe`, #1959).

use std::collections::BTreeSet;
use std::io::Write;
use std::sync::Mutex;
use std::time::Duration;

use lock_recover::lock_or_recover;

use super::game_pipe::{self, NotTheGame};

/// The pipe of the game running as `pid`. Must match `goldsrc-hooks`'
/// `remote::pipe_name` to the character.
pub fn pipe_name(pid: u32) -> String {
    format!(r"\\.\pipe\dodstudio-hl-{pid}")
}

/// The game's events pipe (#434): it writes the pipeline's markers to it.
/// Must match `goldsrc-hooks`' `events::events_pipe_name` to the character.
pub fn events_pipe_name(pid: u32) -> String {
    format!(r"\\.\pipe\dodstudio-hl-{pid}-events")
}

/// Why the game's events pipe wasn't opened.
#[derive(Debug)]
pub enum EventsNotOpened {
    /// There is no such pipe yet, or it couldn't be opened.
    Open(std::io::Error),
    /// It opened, but the game doesn't serve it (#1959): let go of unread.
    NotTheGame(NotTheGame),
}

/// Opens the events pipe of the game running as `pid` to read, if that game
/// serves it.
pub fn open_events_pipe(pid: u32) -> Result<std::fs::File, EventsNotOpened> {
    let pipe = game_pipe::identify_only(std::fs::OpenOptions::new().read(true))
        .open(events_pipe_name(pid))
        .map_err(EventsNotOpened::Open)?;
    game_pipe::check_server(pid, game_pipe::server_pid(&pipe))
        .map_err(EventsNotOpened::NotTheGame)?;
    Ok(pipe)
}

/// Why a command can't be sent as it is.
pub fn check_command(command: &str) -> Result<(), String> {
    if command.trim().is_empty() {
        return Err(crate::messages::game_remote::empty_command());
    }
    if command.len() > 1024 {
        return Err(crate::messages::game_remote::command_too_long(
            command.len(),
        ));
    }
    if command.chars().any(|c| c.is_control() && c != '\t') {
        return Err(crate::messages::game_remote::command_has_control_character(
            command,
        ));
    }
    Ok(())
}

/// What happened to a send.
#[derive(Debug, PartialEq, Eq)]
pub enum Sent {
    /// The game took the commands; it runs them on its next frame.
    Delivered,
    /// No game with that process id is listening: it wasn't started by
    /// Studio, or its hooks are off.
    NotListening,
}

/// The pipe serves one client at a time; a second one gets "busy" and tries
/// again this many times, this far apart.
const BUSY_RETRIES: u32 = 20;
const BUSY_WAIT: Duration = Duration::from_millis(25);
/// `ERROR_PIPE_BUSY`.
const ERROR_PIPE_BUSY: i32 = 231;

/// The (game, server) pairs whose refusal is in the activity log already: the
/// hand-over probes and the preview poll send every 500 ms, and most callers
/// drop the error, so the log names the process that took the pipe once.
static LOGGED_REFUSALS: Mutex<BTreeSet<(u32, Option<u32>)>> = Mutex::new(BTreeSet::new());

/// Sends `commands` to the game running as `pid`, one per line. A pipe of
/// that name served by another process gets nothing, and is an error, logged
/// once per game and server.
pub fn send_console_commands(pid: u32, commands: &[String]) -> Result<Sent, String> {
    send_console_commands_from(pid, commands, game_pipe::server_pid)
}

/// [`send_console_commands`], with `server_pid` saying which process serves a
/// pipe.
fn send_console_commands_from(
    pid: u32,
    commands: &[String],
    server_pid: impl Fn(&std::fs::File) -> Option<u32>,
) -> Result<Sent, String> {
    for command in commands {
        check_command(command)?;
    }
    let name = pipe_name(pid);
    let mut attempt = 0;
    let mut pipe = loop {
        match open_command_pipe(&name) {
            Ok(pipe) => break pipe,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Sent::NotListening),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && attempt < BUSY_RETRIES => {
                attempt += 1;
                std::thread::sleep(BUSY_WAIT);
            }
            Err(e) => return Err(crate::messages::game_remote::could_not_open_pipe(name, e)),
        }
    };
    // Checked before anything is written: a server that reads nothing can't
    // impersonate Studio's user at any level.
    let server = server_pid(&pipe);
    if let Err(why) = game_pipe::check_server(pid, server) {
        let line = why.line(&name, pid);
        if lock_or_recover(&LOGGED_REFUSALS).insert((pid, server)) {
            crate::log_markdown(&line);
        }
        return Err(line);
    }
    let mut message = commands.join("\n");
    message.push('\n');
    pipe.write_all(message.as_bytes())
        .and_then(|()| pipe.flush())
        .map_err(|e| crate::messages::game_remote::could_not_write_to_pipe(name, e))?;
    Ok(Sent::Delivered)
}

/// Opens the command pipe `name` to write, at the identification level.
fn open_command_pipe(name: &str) -> std::io::Result<std::fs::File> {
    game_pipe::identify_only(std::fs::OpenOptions::new().write(true)).open(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pipe_is_named_after_the_game_process() {
        // goldsrc-hooks' remote.rs pins the same string.
        assert_eq!(pipe_name(4242), r"\\.\pipe\dodstudio-hl-4242");
    }

    #[test]
    fn the_events_pipe_is_named_after_the_game_process() {
        // goldsrc-hooks' events.rs pins the same string.
        assert_eq!(events_pipe_name(4242), r"\\.\pipe\dodstudio-hl-4242-events");
    }

    #[test]
    fn a_command_must_be_one_short_line() {
        assert!(check_command("viewdemo \"temp demos/a_preview\"").is_ok());
        assert!(check_command("echo a;echo b").is_ok());
        assert!(check_command("   ").is_err());
        assert!(check_command("echo a\necho b").is_err());
        assert!(check_command(&"x".repeat(1025)).is_err());
    }

    #[test]
    fn a_game_with_no_pipe_is_reported_as_not_listening() {
        // No process has this id's pipe; the send says so rather than failing.
        assert_eq!(
            send_console_commands(u32::MAX - 7, &["echo hi".to_string()]),
            Ok(Sent::NotListening)
        );
    }

    #[test]
    fn a_bad_command_is_refused_before_anything_is_opened() {
        assert!(send_console_commands(u32::MAX - 7, &["a\nb".to_string()]).is_err());
    }
}

/// Real pipes, served by this test process under a pid that isn't its own:
/// one whose server is someone else, and one that reads and impersonates.
#[cfg(all(test, windows))]
mod pipe_tests {
    use super::*;
    use std::io::Read;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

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
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn ImpersonateNamedPipeClient(pipe: *mut std::ffi::c_void) -> i32;
        fn RevertToSelf() -> i32;
        fn OpenThreadToken(
            thread: *mut std::ffi::c_void,
            access: u32,
            open_as_self: i32,
            token: *mut *mut std::ffi::c_void,
        ) -> i32;
        fn GetTokenInformation(
            token: *mut std::ffi::c_void,
            class: u32,
            info: *mut std::ffi::c_void,
            length: u32,
            returned: *mut u32,
        ) -> i32;
    }

    /// A one-way byte pipe the server reads, as the hook's command pipe is.
    fn make_command_pipe(name: &str) -> std::fs::File {
        const PIPE_ACCESS_INBOUND: u32 = 1;
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` is a NUL-ended name; no security attributes.
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_INBOUND,
                0,
                1,
                0,
                4096,
                0,
                std::ptr::null_mut(),
            )
        };
        assert!(!handle.is_null() && handle as isize != -1, "pipe not made");
        // SAFETY: a fresh, valid handle this test owns.
        std::fs::File::from(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    #[test]
    fn a_pipe_another_process_serves_gets_no_command() {
        let pid = std::process::id().wrapping_add(24);
        let name = pipe_name(pid);
        let mut server = make_command_pipe(&name);
        let other = pid.wrapping_add(4);
        let sent = send_console_commands_from(pid, &["echo hi".to_string()], |_| Some(other));
        assert_eq!(sent, Err(NotTheGame::Other(other).line(&name, pid)));
        // The client has let go, and wrote nothing before it did.
        let mut got = [0u8; 16];
        assert!(!matches!(server.read(&mut got), Ok(n) if n > 0));
    }

    #[test]
    fn a_pipe_whose_server_is_unknown_gets_no_command() {
        let pid = std::process::id().wrapping_add(28);
        let name = pipe_name(pid);
        let mut server = make_command_pipe(&name);
        let sent = send_console_commands_from(pid, &["echo hi".to_string()], |_| None);
        assert_eq!(sent, Err(NotTheGame::Unknown.line(&name, pid)));
        let mut got = [0u8; 16];
        assert!(!matches!(server.read(&mut got), Ok(n) if n > 0));
    }

    /// A one-way byte pipe the server writes, as the hook's events pipe is.
    fn make_events_pipe(name: &str) -> std::fs::File {
        const PIPE_ACCESS_OUTBOUND: u32 = 2;
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` is a NUL-ended name; no security attributes.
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
        assert!(!handle.is_null() && handle as isize != -1, "pipe not made");
        // SAFETY: a fresh, valid handle this test owns.
        std::fs::File::from(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    /// The real server check, not an injected one: this test process serves
    /// the pipe of a game it isn't and never registered as a fake game.
    #[test]
    fn a_pipe_another_process_serves_gets_no_command_end_to_end() {
        let pid = std::process::id().wrapping_add(36);
        let name = pipe_name(pid);
        let mut server = make_command_pipe(&name);
        let sent = send_console_commands(pid, &["echo hi".to_string()]);
        assert_eq!(
            sent,
            Err(NotTheGame::Other(std::process::id()).line(&name, pid))
        );
        let mut got = [0u8; 16];
        assert!(!matches!(server.read(&mut got), Ok(n) if n > 0));
    }

    #[test]
    fn an_events_pipe_another_process_serves_is_not_opened() {
        let pid = std::process::id().wrapping_add(40);
        let _server = make_events_pipe(&events_pipe_name(pid));
        let refused = match open_events_pipe(pid) {
            Err(EventsNotOpened::NotTheGame(why)) => Some(why),
            _ => None,
        };
        assert_eq!(refused, Some(NotTheGame::Other(std::process::id())));
    }

    /// The hand-over probes send every 500 ms and drop the error: the log
    /// names the process that took the pipe once, not once per probe.
    #[test]
    fn a_refused_command_pipe_is_logged_once_per_game_and_server() {
        // Held while the log is written and read back: another test moves its folder.
        let _guard = crate::lock_or_recover(&crate::activity_log_tests::ENV_VAR_TEST_MUTEX);
        let pid = std::process::id().wrapping_add(44);
        let name = pipe_name(pid);
        let other = pid.wrapping_add(4);
        let line = NotTheGame::Other(other).line(&name, pid);
        // An earlier run whose process had this id may have logged it today.
        let before = times_logged(&line);
        for _ in 0..2 {
            // A new instance each time: the old one keeps its gone client.
            let _server = make_command_pipe(&name);
            let sent = send_console_commands_from(pid, &["echo hi".to_string()], |_| Some(other));
            assert_eq!(sent, Err(line.clone()));
        }
        assert_eq!(
            times_logged(&line),
            before + 1,
            "{}",
            crate::activity_log_dir().display()
        );
    }

    /// The activity log's lines holding `line`, in every day's file, so a
    /// line written just before midnight is counted.
    fn times_logged(line: &str) -> usize {
        std::fs::read_dir(crate::activity_log_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("activity_"))
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .map(|log| log.lines().filter(|l| l.contains(line)).count())
            .sum()
    }

    /// A server that reads a command and then impersonates the client gets a
    /// token that can only say who Studio's user is, not act as them.
    #[test]
    fn a_server_that_reads_a_command_can_only_identify_studios_user() {
        const TOKEN_QUERY: u32 = 0x0008;
        /// `TOKEN_INFORMATION_CLASS::TokenImpersonationLevel`.
        const TOKEN_IMPERSONATION_LEVEL: u32 = 9;
        /// `SECURITY_IMPERSONATION_LEVEL::SecurityIdentification`.
        const SECURITY_IDENTIFICATION_LEVEL: u32 = 1;
        let name = pipe_name(std::process::id().wrapping_add(32));
        let mut server = make_command_pipe(&name);
        let mut client = open_command_pipe(&name).unwrap();
        client.write_all(b"echo hi\n").unwrap();
        let mut got = [0u8; 8];
        server.read_exact(&mut got).unwrap();
        // SAFETY: a pipe this test owns; the impersonation ends in this block
        // and the token handle is closed in it.
        let level = unsafe {
            assert_ne!(ImpersonateNamedPipeClient(server.as_raw_handle()), 0);
            let mut token = std::ptr::null_mut();
            let opened = OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token);
            let mut level = u32::MAX;
            let mut size = 0u32;
            let read = opened != 0
                && GetTokenInformation(
                    token,
                    TOKEN_IMPERSONATION_LEVEL,
                    (&mut level as *mut u32).cast(),
                    4,
                    &mut size,
                ) != 0;
            if opened != 0 {
                CloseHandle(token);
            }
            RevertToSelf();
            read.then_some(level)
        };
        assert_eq!(level, Some(SECURITY_IDENTIFICATION_LEVEL));
    }
}
