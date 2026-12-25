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
//! the hook log.

// Only the 32-bit pipe servers use it; a host build compiles it for the test.
#![cfg_attr(not(target_arch = "x86"), allow(dead_code))]

use windows_sys::Win32::Foundation::HANDLE;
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
/// name first (see the module doc; `GetLastError` then says why).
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
