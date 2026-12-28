//! The one instance each of the hook's pipe servers makes for the game's
//! life (the command, events and cvars pipes; #478, #2265).
//!
//! Each server makes its pipe once, with room for one instance and
//! `FILE_FLAG_FIRST_PIPE_INSTANCE`, and frees it between clients with
//! `DisconnectNamedPipe` only, never closing it while the game runs. A name
//! some other process made first is then refused, not shared: had the hook
//! made a second instance of it, Studio could reach the other program's and
//! talk to it as if it were the game. And as the hook never closes its
//! instance, no other process can make the name between two clients. A
//! server whose create is refused serves nothing that session, and says so in
//! the hook log ([`not_made_line`]).

// Only the 32-bit pipe servers use it; a host build compiles it for the test.
#![cfg_attr(
    not(target_arch = "x86"),
    allow(
        dead_code,
        reason = "only the 32-bit pipe servers use it; a host build compiles it for the tests"
    )
)]

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, HANDLE};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_FIRST_PIPE_INSTANCE;
use windows_sys::Win32::System::Pipes::{
    CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};

/// What a server's one pipe instance is.
pub struct OneInstance<'a> {
    /// The pipe's full name, `\\.\pipe\...`.
    pub name: &'a str,
    /// Which way the data goes: `PIPE_ACCESS_INBOUND` or `PIPE_ACCESS_OUTBOUND`.
    pub access: u32,
    /// The output buffer's size to ask for, in bytes.
    pub out_buffer_bytes: u32,
    /// The input buffer's size to ask for, in bytes.
    pub in_buffer_bytes: u32,
    /// Who may open it: `None` for the default security descriptor.
    pub security: Option<&'a crate::pipe_security::OwnerOnly>,
}

/// Makes `pipe`'s one instance, in byte mode, refusing remote clients:
/// `INVALID_HANDLE_VALUE` when it can't, also when anything else made the
/// name first (see the module doc; `GetLastError` then says why, for
/// [`not_made_line`]).
pub fn make_one_instance(pipe: &OneInstance) -> HANDLE {
    let wide: Vec<u16> = pipe.name.encode_utf16().chain([0]).collect();
    let security = pipe
        .security
        .map_or(std::ptr::null(), |security| security.attributes());
    // Safety: a NUL-terminated name, plain flags, and either no descriptor or
    // one that `pipe` borrows for the call.
    unsafe {
        CreateNamedPipeW(
            wide.as_ptr(),
            pipe.access | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            pipe.out_buffer_bytes,
            pipe.in_buffer_bytes,
            0,
            security,
        )
    }
}

/// The hook log's words for a [`make_one_instance`] of `name` that failed
/// with Windows error `error`, without the server's prefix or what it does
/// instead. Access denied (5) or pipe busy (231) is nearly always another
/// program holding the name (#2265), which the bare number doesn't tell a
/// reader from a permissions fault, so the line says so.
pub fn not_made_line(name: &str, error: u32) -> String {
    match error {
        ERROR_ACCESS_DENIED | ERROR_PIPE_BUSY => format!(
            "could not create {name} (error {error}): another program already has this name (#2265)"
        ),
        _ => format!("could not create {name} (error {error})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_taken_by_another_program_is_named_as_such() {
        let name = r"\\.\pipe\dodstudio-hl-4242";
        for error in [5, 231] {
            let line = not_made_line(name, error);
            assert!(
                line.starts_with(&format!("could not create {name} (error {error})")),
                "{line}"
            );
            assert!(line.contains("another program already has"), "{line}");
        }
    }

    #[test]
    fn any_other_error_keeps_the_plain_line() {
        assert_eq!(
            not_made_line(r"\\.\pipe\dodstudio-hl-4242", 2),
            r"could not create \\.\pipe\dodstudio-hl-4242 (error 2)"
        );
    }
}
