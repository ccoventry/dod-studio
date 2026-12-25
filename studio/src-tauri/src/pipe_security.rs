//! A security descriptor that lets only Studio's own user and SYSTEM open
//! the pipe other copies hand their files over on (`open_files.rs`, #2080).
//!
//! A pipe made with the default descriptor also grants read access to
//! Everyone and to anonymous logons. While the pipe only took requests, a
//! read-only open was refused anyway; now that it is duplex (the running copy
//! answers), another account could connect read-only and hold an instance
//! for the read deadline, filling the activity log and making real senders
//! open windows of their own. [`OwnerOnly`] holds a DACL with exactly two
//! entries: the user Studio runs as, and SYSTEM, both allowed to read and
//! write. The hook DLL's pipes use the same descriptor, read-only
//! (`goldsrc-hooks/src/pipe_security.rs`, #478).
//!
//! The user's entry is the same in an elevated and a non-elevated token, so
//! the descriptor also carries a mandatory label at Studio's own integrity
//! level with no-write-up: a copy at a lower level (a non-elevated one, when
//! Studio runs as administrator) can't open the pipe, as with the default
//! descriptor, and opens its files in a window of its own. Without the label
//! any non-elevated program could hand paths to an elevated Studio.

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACL, ACL_REVISION, AddAccessAllowedAce, AddMandatoryAce,
    CreateWellKnownSid, GetLengthSid, GetTokenInformation, InitializeAcl,
    InitializeSecurityDescriptor, SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR, SECURITY_MAX_SID_SIZE,
    SYSTEM_MANDATORY_LABEL_ACE, SetSecurityDescriptorDacl, SetSecurityDescriptorSacl,
    TOKEN_INFORMATION_CLASS, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TOKEN_USER, TokenIntegrityLevel,
    TokenUser, WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_GENERIC_READ, FILE_GENERIC_WRITE};
use windows_sys::Win32::System::SystemServices::{
    SECURITY_DESCRIPTOR_REVISION, SYSTEM_MANDATORY_LABEL_NO_WRITE_UP,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// What each of the two entries may do: open the pipe to read and write, and
/// (part of the write rights) make further instances of it, which the
/// serving copy does for every request.
pub const OWNER_ACCESS: u32 = FILE_GENERIC_READ | FILE_GENERIC_WRITE;

/// The descriptor and the buffers it points into; keep it alive while the
/// pipe is made with [`OwnerOnly::attributes`].
pub struct OwnerOnly {
    /// `TOKEN_USER` followed by the user's SID.
    _user: Vec<u64>,
    /// `TOKEN_MANDATORY_LABEL` followed by Studio's integrity SID.
    _integrity: Vec<u64>,
    _system: Vec<u64>,
    /// The DACL the descriptor points at.
    _acl: Vec<u64>,
    /// The SACL the descriptor points at: the integrity label alone.
    _sacl: Vec<u64>,
    descriptor: Box<SECURITY_DESCRIPTOR>,
    attributes: SECURITY_ATTRIBUTES,
}

impl OwnerOnly {
    /// `None` when Windows wouldn't say who Studio runs as; the caller then
    /// makes no pipe rather than an open one.
    pub fn new() -> Option<Box<Self>> {
        // Safety: each call writes only into the buffers given, sized as the
        // calls ask; every pointer kept points into a buffer `Self` owns.
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return None;
            }
            let user = token_information(token, TokenUser);
            let integrity = token_information(token, TokenIntegrityLevel);
            CloseHandle(token);
            let (user, integrity) = (user?, integrity?);
            let user_sid = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            let integrity_sid = (*integrity.as_ptr().cast::<TOKEN_MANDATORY_LABEL>())
                .Label
                .Sid;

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
                || AddAccessAllowedAce(acl_ptr, ACL_REVISION, OWNER_ACCESS, user_sid) == 0
                || AddAccessAllowedAce(acl_ptr, ACL_REVISION, OWNER_ACCESS, system_sid) == 0
            {
                return None;
            }

            // Labelling an object at the creator's own level needs no
            // privilege; only a higher label would.
            let label =
                std::mem::size_of::<SYSTEM_MANDATORY_LABEL_ACE>() - std::mem::size_of::<u32>();
            let sacl_size =
                std::mem::size_of::<ACL>() + label + GetLengthSid(integrity_sid) as usize;
            let mut sacl = vec![0u64; sacl_size.div_ceil(8)];
            let sacl_ptr = sacl.as_mut_ptr().cast::<ACL>();
            if InitializeAcl(sacl_ptr, sacl_size as u32, ACL_REVISION) == 0
                || AddMandatoryAce(
                    sacl_ptr,
                    ACL_REVISION,
                    0,
                    SYSTEM_MANDATORY_LABEL_NO_WRITE_UP,
                    integrity_sid,
                ) == 0
            {
                return None;
            }

            let mut descriptor: Box<SECURITY_DESCRIPTOR> = Box::new(std::mem::zeroed());
            let descriptor_ptr = (&mut *descriptor as *mut SECURITY_DESCRIPTOR).cast();
            if InitializeSecurityDescriptor(descriptor_ptr, SECURITY_DESCRIPTOR_REVISION) == 0
                || SetSecurityDescriptorDacl(descriptor_ptr, 1, acl_ptr, 0) == 0
                || SetSecurityDescriptorSacl(descriptor_ptr, 1, sacl_ptr, 0) == 0
            {
                return None;
            }
            let mut this = Box::new(Self {
                _user: user,
                _integrity: integrity,
                _system: system,
                _acl: acl,
                _sacl: sacl,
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

/// `class` of `token`, in a buffer aligned for the struct it holds, or
/// `None` when Windows wouldn't say.
///
/// # Safety
/// `token` is an open token handle with `TOKEN_QUERY`.
unsafe fn token_information(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Option<Vec<u64>> {
    let mut size = 0u32;
    // Safety: the first call only reports the size; the second writes into a
    // buffer of that size.
    unsafe {
        GetTokenInformation(token, class, std::ptr::null_mut(), 0, &mut size);
        let mut info = vec![0u64; (size as usize).div_ceil(8).max(1)];
        let got = GetTokenInformation(token, class, info.as_mut_ptr().cast(), size, &mut size);
        (got != 0).then_some(info)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Security::{
        ACE_HEADER, EqualSid, GetAce, GetSecurityDescriptorDacl, GetSecurityDescriptorSacl, PSID,
    };
    use windows_sys::Win32::System::SystemServices::SYSTEM_MANDATORY_LABEL_ACE_TYPE;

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
    fn only_studios_user_and_system_may_open_the_pipe() {
        let owner_only = OwnerOnly::new().expect("a descriptor");
        let (mut present, mut defaulted) = (0, 0);
        let mut acl: *mut ACL = std::ptr::null_mut();
        // Read through the attributes, as CreateNamedPipeW does.
        // Safety: the descriptor `owner_only` keeps alive; GetAce points into
        // its DACL.
        let entries: Vec<(Vec<u8>, u32)> = unsafe {
            let descriptor = (*owner_only.attributes()).lpSecurityDescriptor;
            assert_ne!(
                GetSecurityDescriptorDacl(descriptor, &mut present, &mut acl, &mut defaulted),
                0
            );
            assert!(
                present != 0 && !acl.is_null(),
                "a DACL: without one everyone is let in"
            );
            (0..u32::from((*acl).AceCount))
                .map(|i| {
                    let mut ace: *mut std::ffi::c_void = std::ptr::null_mut();
                    assert_ne!(GetAce(acl, i, &mut ace), 0);
                    let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
                    let sid: PSID = (&raw mut (*ace).SidStart).cast();
                    let len = GetLengthSid(sid) as usize;
                    let bytes = std::slice::from_raw_parts(sid.cast::<u8>(), len).to_vec();
                    (bytes, (*ace).Mask)
                })
                .collect()
        };
        assert_eq!(entries.len(), 2, "the user and SYSTEM, no one else");
        assert!(entries.iter().all(|(_, mask)| *mask == OWNER_ACCESS));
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

    /// This process's integrity SID, read from its token.
    fn own_integrity_sid() -> Vec<u8> {
        // Safety: a token opened to query and closed after; the SID is
        // copied out of the buffer before it goes.
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            assert_ne!(
                OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token),
                0
            );
            let info = token_information(token, TokenIntegrityLevel).expect("an integrity level");
            CloseHandle(token);
            let sid = (*info.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
            std::slice::from_raw_parts(sid.cast::<u8>(), GetLengthSid(sid) as usize).to_vec()
        }
    }

    /// A copy at a lower integrity level (a non-elevated one beside an
    /// elevated Studio) may not write to the pipe (#2080's review).
    #[test]
    fn the_pipe_is_labelled_at_studios_own_level_with_no_write_up() {
        let owner_only = OwnerOnly::new().expect("a descriptor");
        let (mut present, mut defaulted) = (0, 0);
        let mut sacl: *mut ACL = std::ptr::null_mut();
        // Safety: the descriptor `owner_only` keeps alive; GetAce points into
        // its SACL.
        let labels: Vec<(u8, u32, Vec<u8>)> = unsafe {
            let descriptor = (*owner_only.attributes()).lpSecurityDescriptor;
            assert_ne!(
                GetSecurityDescriptorSacl(descriptor, &mut present, &mut sacl, &mut defaulted),
                0
            );
            assert!(present != 0 && !sacl.is_null(), "a SACL holding the label");
            (0..u32::from((*sacl).AceCount))
                .map(|i| {
                    let mut ace: *mut std::ffi::c_void = std::ptr::null_mut();
                    assert_ne!(GetAce(sacl, i, &mut ace), 0);
                    let kind = (*ace.cast::<ACE_HEADER>()).AceType;
                    let ace = ace.cast::<SYSTEM_MANDATORY_LABEL_ACE>();
                    let sid: PSID = (&raw mut (*ace).SidStart).cast();
                    let len = GetLengthSid(sid) as usize;
                    let bytes = std::slice::from_raw_parts(sid.cast::<u8>(), len).to_vec();
                    (kind, (*ace).Mask, bytes)
                })
                .collect()
        };
        assert_eq!(
            labels,
            [(
                SYSTEM_MANDATORY_LABEL_ACE_TYPE as u8,
                SYSTEM_MANDATORY_LABEL_NO_WRITE_UP,
                own_integrity_sid()
            )]
        );
    }
}
