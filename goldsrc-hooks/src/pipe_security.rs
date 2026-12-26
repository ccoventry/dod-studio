//! A security descriptor that lets only the game's own user and SYSTEM open a
//! named pipe (#478).
//!
//! A pipe made with the default descriptor also grants read access to
//! Everyone and to anonymous logons, so another account on the PC could read
//! what the pipe sends, or take a single-instance pipe's one connection and
//! keep Studio out (#2161). [`OwnerOnly`] holds a DACL with exactly two
//! entries: the user the game runs as, and SYSTEM, both allowed only to read
//! ([`OwnerOnly::new`], for a pipe the game writes to) or only to write
//! ([`OwnerOnly::for_writers`], for one Studio writes to).

#![cfg_attr(
    not(target_arch = "x86"),
    allow(
        dead_code,
        reason = "only the 32-bit pipe servers use it; a host build compiles it for the test"
    )
)]

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACL, ACL_REVISION, AddAccessAllowedAce, CreateWellKnownSid, GetLengthSid,
    GetTokenInformation, InitializeAcl, InitializeSecurityDescriptor, SECURITY_ATTRIBUTES,
    SECURITY_DESCRIPTOR, SECURITY_MAX_SID_SIZE, SetSecurityDescriptorDacl, TOKEN_QUERY, TOKEN_USER,
    TokenUser, WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES,
};
use windows_sys::Win32::System::SystemServices::SECURITY_DESCRIPTOR_REVISION;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// The descriptor and the buffers it points into; keep it alive while the
/// pipe is made with [`OwnerOnly::attributes`].
pub struct OwnerOnly {
    /// `TOKEN_USER` followed by the user's SID.
    _user: Vec<u64>,
    _system: Vec<u64>,
    /// The DACL the descriptor points at.
    _acl: Vec<u64>,
    descriptor: Box<SECURITY_DESCRIPTOR>,
    attributes: SECURITY_ATTRIBUTES,
}

/// What a writer's entry allows: writing, and the `FILE_READ_ATTRIBUTES`
/// (and `SYNCHRONIZE`, part of `FILE_GENERIC_WRITE`) that `CreateFileW` asks
/// for with every open, so Studio's write-only open is let in. No
/// `FILE_READ_DATA`: nothing is read from an inbound pipe's client end.
pub const WRITER_ACCESS: u32 = FILE_GENERIC_WRITE | FILE_READ_ATTRIBUTES;

impl OwnerOnly {
    /// For a pipe the game writes to: the user and SYSTEM may read it.
    /// `None` when Windows wouldn't say who the game runs as; the caller then
    /// makes no pipe rather than an open one.
    pub fn new() -> Option<Box<Self>> {
        Self::allowing(FILE_GENERIC_READ)
    }

    /// For a pipe the game reads from (`remote`'s): the user and SYSTEM may
    /// write to it. `None` as for [`OwnerOnly::new`].
    pub fn for_writers() -> Option<Box<Self>> {
        Self::allowing(WRITER_ACCESS)
    }

    /// The descriptor whose two entries each allow `access`.
    fn allowing(access: u32) -> Option<Box<Self>> {
        // Safety: each call writes only into the buffers given, sized as the
        // calls ask; every pointer kept points into a buffer `Self` owns.
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return None;
            }
            let mut size = 0u32;
            GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut size);
            let mut user = vec![0u64; (size as usize).div_ceil(8).max(1)];
            let got =
                GetTokenInformation(token, TokenUser, user.as_mut_ptr().cast(), size, &mut size);
            CloseHandle(token);
            if got == 0 {
                return None;
            }
            let user_sid = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;

            let mut system = vec![0u64; (SECURITY_MAX_SID_SIZE as usize).div_ceil(8)];
            let mut system_size = SECURITY_MAX_SID_SIZE;
            if CreateWellKnownSid(
                WinLocalSystemSid,
                std::ptr::null_mut(),
                system.as_mut_ptr().cast(),
                &mut system_size,
            ) == 0
            {
                return None;
            }
            let system_sid = system.as_mut_ptr().cast();

            // An ACE's size counts its SID in place of its SidStart field.
            let ace = std::mem::size_of::<ACCESS_ALLOWED_ACE>() - std::mem::size_of::<u32>();
            let acl_size = std::mem::size_of::<ACL>()
                + 2 * ace
                + GetLengthSid(user_sid) as usize
                + GetLengthSid(system_sid) as usize;
            let mut acl = vec![0u64; acl_size.div_ceil(8)];
            let acl_ptr = acl.as_mut_ptr().cast::<ACL>();
            if InitializeAcl(acl_ptr, acl_size as u32, ACL_REVISION) == 0
                || AddAccessAllowedAce(acl_ptr, ACL_REVISION, access, user_sid) == 0
                || AddAccessAllowedAce(acl_ptr, ACL_REVISION, access, system_sid) == 0
            {
                return None;
            }

            let mut descriptor: Box<SECURITY_DESCRIPTOR> = Box::new(std::mem::zeroed());
            let descriptor_ptr = (&mut *descriptor as *mut SECURITY_DESCRIPTOR).cast();
            if InitializeSecurityDescriptor(descriptor_ptr, SECURITY_DESCRIPTOR_REVISION) == 0
                || SetSecurityDescriptorDacl(descriptor_ptr, 1, acl_ptr, 0) == 0
            {
                return None;
            }
            let mut this = Box::new(Self {
                _user: user,
                _system: system,
                _acl: acl,
                descriptor,
                attributes: std::mem::zeroed(),
            });
            this.attributes = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: (&mut *this.descriptor as *mut SECURITY_DESCRIPTOR).cast(),
                bInheritHandle: 0,
            };
            Some(this)
        }
    }

    /// For `CreateNamedPipeW`'s security argument.
    pub fn attributes(&self) -> *const SECURITY_ATTRIBUTES {
        &self.attributes
    }
}

/// What the tests here and `cvar_list`'s, on the pipe really served, share.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use windows_sys::Win32::Foundation::{GENERIC_READ, GetLastError, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Security::{
        DACL_SECURITY_INFORMATION, GetAce, GetKernelObjectSecurity, GetSecurityDescriptorDacl,
        ImpersonateAnonymousToken, PSECURITY_DESCRIPTOR, PSID, RevertToSelf,
    };
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, OPEN_EXISTING};
    use windows_sys::Win32::System::Threading::GetCurrentThread;

    pub const ERROR_ACCESS_DENIED: u32 = 5;

    pub fn wide(name: &str) -> Vec<u16> {
        name.encode_utf16().chain([0]).collect()
    }

    /// The SIDs `descriptor`'s DACL names, and each one's access mask; `None`
    /// without a DACL, which lets everyone in.
    ///
    /// # Safety
    /// `descriptor` is a whole security descriptor.
    pub unsafe fn entries(descriptor: PSECURITY_DESCRIPTOR) -> Option<Vec<(Vec<u8>, u32)>> {
        let (mut present, mut defaulted) = (0, 0);
        let mut acl: *mut ACL = std::ptr::null_mut();
        // Safety: the caller's promise; GetAce points into the DACL.
        unsafe {
            assert_ne!(
                GetSecurityDescriptorDacl(descriptor, &mut present, &mut acl, &mut defaulted),
                0
            );
            if present == 0 || acl.is_null() {
                return None;
            }
            let entries = (0..(*acl).AceCount as u32).map(|i| {
                let mut ace: *mut std::ffi::c_void = std::ptr::null_mut();
                assert_ne!(GetAce(acl, i, &mut ace), 0);
                let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
                let sid: PSID = (&raw mut (*ace).SidStart).cast();
                let len = GetLengthSid(sid) as usize;
                let bytes = std::slice::from_raw_parts(sid.cast::<u8>(), len).to_vec();
                (bytes, (*ace).Mask)
            });
            Some(entries.collect())
        }
    }

    /// [`entries`] of the pipe an open handle is to, as Windows has them.
    pub fn entries_of_handle(pipe: HANDLE) -> Option<Vec<(Vec<u8>, u32)>> {
        let mut buffer = vec![0u64; 128];
        let mut needed = 0;
        // Safety: a buffer of the size given, filled before it is read.
        unsafe {
            let size = (buffer.len() * 8) as u32;
            let descriptor = buffer.as_mut_ptr().cast();
            let got = GetKernelObjectSecurity(
                pipe,
                DACL_SECURITY_INFORMATION,
                descriptor,
                size,
                &mut needed,
            );
            assert_ne!(got, 0, "error {}", GetLastError());
            entries(descriptor)
        }
    }

    /// Opens the pipe `name` to read: the Windows error, or 0 when it opened.
    pub fn open_error(name: &str) -> u32 {
        open_error_for(name, GENERIC_READ)
    }

    /// Opens the pipe `name` asking for `access`: the Windows error, or 0
    /// when it opened.
    pub fn open_error_for(name: &str, access: u32) -> u32 {
        // Safety: a NUL-terminated name; the handle is closed here.
        unsafe {
            let client = CreateFileW(
                wide(name).as_ptr(),
                access,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if client == INVALID_HANDLE_VALUE {
                return GetLastError();
            }
            CloseHandle(client);
            0
        }
    }

    /// [`open_error`] as the anonymous logon, an identity other than the
    /// user's.
    pub fn open_error_as_anonymous(name: &str) -> u32 {
        open_error_as_anonymous_for(name, GENERIC_READ)
    }

    /// [`open_error_for`] as the anonymous logon.
    pub fn open_error_as_anonymous_for(name: &str, access: u32) -> u32 {
        // Safety: the impersonation ends before anything else runs on this
        // thread.
        unsafe {
            assert_ne!(ImpersonateAnonymousToken(GetCurrentThread()), 0);
            let error = open_error_for(name, access);
            assert_ne!(RevertToSelf(), 0);
            error
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use windows_sys::Win32::Security::{EqualSid, PSID};

    fn well_known(kind: i32) -> Vec<u8> {
        let mut sid = vec![0u8; SECURITY_MAX_SID_SIZE as usize];
        let mut size = SECURITY_MAX_SID_SIZE;
        // Safety: a buffer of the largest SID size.
        let ok = unsafe {
            CreateWellKnownSid(
                kind,
                std::ptr::null_mut(),
                sid.as_mut_ptr().cast(),
                &mut size,
            )
        };
        assert_ne!(ok, 0);
        sid.truncate(size as usize);
        sid
    }

    #[test]
    fn only_the_games_user_and_system_may_read_the_pipe() {
        let owner_only = OwnerOnly::new().expect("a descriptor");
        // Read through the attributes, as CreateNamedPipeW does.
        // Safety: the descriptor `owner_only` keeps alive.
        let entries = unsafe { entries((*owner_only.attributes()).lpSecurityDescriptor) }
            .expect("a DACL: without one everyone is let in");
        assert_eq!(entries.len(), 2, "the user and SYSTEM, no one else");
        assert!(entries.iter().all(|(_, mask)| *mask == FILE_GENERIC_READ));
        assert_eq!(entries[1].0, well_known(WinLocalSystemSid));
        // WinWorldSid (Everyone) = 1, WinAnonymousSid = 13.
        for nobody in [well_known(1), well_known(13)] {
            for (sid, _) in &entries {
                // Safety: two whole SIDs.
                let same = unsafe { EqualSid(sid.as_ptr() as PSID, nobody.as_ptr() as PSID) };
                assert_eq!(same, 0, "Everyone or Anonymous is allowed");
            }
        }
    }

    #[test]
    fn only_the_games_user_and_system_may_write_to_a_writers_pipe() {
        let for_writers = OwnerOnly::for_writers().expect("a descriptor");
        // Safety: the descriptor `for_writers` keeps alive.
        let entries = unsafe { entries((*for_writers.attributes()).lpSecurityDescriptor) }
            .expect("a DACL: without one everyone is let in");
        assert_eq!(entries.len(), 2, "the user and SYSTEM, no one else");
        assert!(entries.iter().all(|(_, mask)| *mask == WRITER_ACCESS));
        assert_eq!(entries[1].0, well_known(WinLocalSystemSid));
    }

    /// [`open_error_as_anonymous`] on a pipe made with `security`.
    fn open_as_anonymous(tag: &str, security: *const SECURITY_ATTRIBUTES) -> u32 {
        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_OUTBOUND;
        use windows_sys::Win32::System::Pipes::CreateNamedPipeW;

        let name = format!(r"\\.\pipe\dodstudio-security-{}-{tag}", std::process::id());
        // Safety: a NUL-terminated name and a handle this function owns.
        unsafe {
            let pipe = CreateNamedPipeW(
                wide(&name).as_ptr(),
                PIPE_ACCESS_OUTBOUND,
                0,
                1,
                64,
                0,
                0,
                security,
            );
            assert_ne!(pipe, INVALID_HANDLE_VALUE);
            let error = open_error_as_anonymous(&name);
            CloseHandle(pipe);
            error
        }
    }

    #[test]
    fn another_identity_is_refused_where_the_default_lets_it_in() {
        let owner_only = OwnerOnly::new().expect("a descriptor");
        assert_eq!(
            open_as_anonymous("owner", owner_only.attributes()),
            ERROR_ACCESS_DENIED
        );
        // The control: the same open succeeds on a default pipe.
        assert_eq!(open_as_anonymous("default", std::ptr::null()), 0);
    }
}
