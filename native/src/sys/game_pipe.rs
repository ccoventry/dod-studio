//! Opening a game's pipe so that only that game is talked to (#1959).
//!
//! The hook serves its pipes under names any process on the PC can make
//! first (`\\.\pipe\dodstudio-hl-<pid>...`), and Windows says which process
//! serves a pipe only once it is open. So Studio asks for the server's process
//! id right after opening a game's pipe, and lets go of one the game doesn't
//! serve before it writes or reads anything. A pipe Studio writes to is also
//! opened at the identification level: a server that reads what Studio wrote
//! may learn which user Studio runs as, but can't act as that user.

use std::fs::{File, OpenOptions};

/// Who serves a game's pipe, when it isn't the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotTheGame {
    /// This other process serves it.
    Other(u32),
    /// Windows didn't say which process serves it.
    Unknown,
}

impl NotTheGame {
    /// The activity-log line for the pipe `name` of the game running as
    /// `pid`, let go of unused.
    pub fn line(self, name: &str, pid: u32) -> String {
        match self {
            Self::Other(server) => {
                crate::messages::game_remote::pipe_wrong_server(name, pid, server)
            }
            Self::Unknown => crate::messages::game_remote::pipe_unknown_server(name),
        }
    }
}

/// Whether the process `server` may serve a pipe of the game running as
/// `pid`: only that game itself. Any other process is refused, Studio's own
/// included, except in a test build for a pid a test serves as a fake game
/// ([`serve_as_fake_game`]).
pub fn check_server(pid: u32, server: Option<u32>) -> Result<(), NotTheGame> {
    match server {
        Some(server) if server == pid || served_as_fake_game(pid, server) => Ok(()),
        Some(server) => Err(NotTheGame::Other(server)),
        None => Err(NotTheGame::Unknown),
    }
}

/// The pids this process serves pipes for as a fake game.
#[cfg(any(test, feature = "test-fake-game"))]
static FAKE_GAMES: std::sync::RwLock<std::collections::BTreeSet<u32>> =
    std::sync::RwLock::new(std::collections::BTreeSet::new());

/// Lets this process serve the pipes of the game `pid`: Studio's tests stand in
/// for a game with a pipe they serve themselves (`FakeGame` in
/// `studio/src-tauri/src/test_support.rs`). Only test builds have it (the
/// `test-fake-game` feature, which only dev-dependencies turn on, as
/// `test-log-redirect`), and nothing else calls it, so a shipped Studio talks
/// to no pipe it serves itself.
#[cfg(any(test, feature = "test-fake-game"))]
pub fn serve_as_fake_game(pid: u32) {
    lock_recover::write_or_recover(&FAKE_GAMES).insert(pid);
}

/// Whether `server` is this process, serving `pid` as a fake game.
#[cfg(any(test, feature = "test-fake-game"))]
fn served_as_fake_game(pid: u32, server: u32) -> bool {
    server == std::process::id() && lock_recover::read_or_recover(&FAKE_GAMES).contains(&pid)
}

#[cfg(not(any(test, feature = "test-fake-game")))]
fn served_as_fake_game(_pid: u32, _server: u32) -> bool {
    false
}

/// `options`, set to open a pipe at the identification level
/// (`SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`). A plain open lets
/// the server impersonate Studio's user in full once it has read something
/// Studio wrote.
#[cfg(windows)]
pub fn identify_only(options: &mut OpenOptions) -> &mut OpenOptions {
    use std::os::windows::fs::OpenOptionsExt;
    const SECURITY_SQOS_PRESENT: u32 = 0x0010_0000;
    /// `SecurityIdentification << 16`.
    const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
    options.security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
}

/// No pipe server can impersonate a client here.
#[cfg(not(windows))]
pub fn identify_only(options: &mut OpenOptions) -> &mut OpenOptions {
    options
}

/// The pid of the process serving the pipe, when Windows can say.
#[cfg(windows)]
pub fn server_pid(pipe: &File) -> Option<u32> {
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
pub fn server_pid(_pipe: &File) -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_serving_its_own_pipe_is_talked_to() {
        assert_eq!(check_server(4242, Some(4242)), Ok(()));
    }

    #[test]
    fn another_process_serving_the_games_pipe_is_refused() {
        let game = std::process::id().wrapping_add(8);
        let other = std::process::id().wrapping_add(4);
        assert_eq!(
            check_server(game, Some(other)),
            Err(NotTheGame::Other(other))
        );
    }

    #[test]
    fn a_pipe_whose_server_windows_cannot_name_is_refused() {
        assert_eq!(check_server(4242, None), Err(NotTheGame::Unknown));
    }

    #[test]
    fn studios_own_process_serves_only_a_registered_fake_game() {
        let own = std::process::id();
        // Odd, so no real process has it, and no other test serves it.
        let fake = own.wrapping_add(1);
        let unregistered = own.wrapping_add(3);
        serve_as_fake_game(fake);
        assert_eq!(check_server(fake, Some(own)), Ok(()));
        assert_eq!(
            check_server(unregistered, Some(own)),
            Err(NotTheGame::Other(own))
        );
        // Being a fake game lets no other process serve its pipe.
        let other = own.wrapping_add(5);
        assert_eq!(
            check_server(fake, Some(other)),
            Err(NotTheGame::Other(other))
        );
    }

    #[test]
    fn the_refusal_line_names_the_pipe_and_both_processes() {
        let line = NotTheGame::Other(7).line("PIPE", 4242);
        assert!(line.contains("PIPE") && line.contains('7') && line.contains("4242"));
        assert!(NotTheGame::Unknown.line("PIPE", 4242).contains("PIPE"));
    }
}
