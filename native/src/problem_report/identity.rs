//! Who a problem report hides (#934): the Windows profile folder and the
//! other spellings of its name that a log or a crash dump can hold.

/// The folder that holds every profile, as a path segment (any case).
pub const USERS_FOLDER: &str = "users";

/// The names a report takes out of the files it attaches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    /// The profile folder, `D:\Users\<name>` (`%USERPROFILE%`).
    pub profile: String,
    /// The profile folder's 8.3 short name (`JOHNSM~1`), which `%TEMP%` often
    /// uses for a name with a space or over 8 letters; `None` when it has
    /// none or it is the same as the long one.
    pub short_name: Option<String>,
    /// The profile folder's name in the 8-bit ANSI code page, as a GoldSrc
    /// process holds a path, when it differs from its UTF-8 bytes (a
    /// non-ASCII name). Only crash dumps are searched for it.
    pub ansi_name: Option<Vec<u8>>,
    /// This PC's name (`COMPUTERNAME`): a crash dump's memory holds it in
    /// more places than its environment block.
    pub computer_name: Option<String>,
    /// The Steam account last signed in on this PC (Steam's
    /// `AutoLoginUser`): the game's memory holds it outside the
    /// `SteamUser=` variable too (#1621).
    pub steam_login: Option<String>,
}

impl Identity {
    /// An identity with only a profile folder (tests, and a PC whose short
    /// name can't be read).
    pub fn from_profile(profile: &str) -> Self {
        Self {
            profile: profile.to_string(),
            ..Self::default()
        }
    }

    /// The profile folder's own name, the part after its last separator.
    pub fn profile_name(&self) -> Option<&str> {
        self.profile
            .split(['\\', '/'])
            .rfind(|p| !p.is_empty() && !p.ends_with(':'))
    }

    /// The folder the profile sits in when it is not `Users` (a redirected
    /// or domain profile, `E:\Profiles\<name>`), so its name is hidden after
    /// that folder too (#1621). `None` under `Users` or right on a drive.
    pub fn home_folder(&self) -> Option<&str> {
        let mut parts = self
            .profile
            .split(['\\', '/'])
            .filter(|p| !p.is_empty())
            .rev();
        parts.next()?;
        parts
            .next()
            .filter(|f| !f.ends_with(':') && !f.eq_ignore_ascii_case(USERS_FOLDER))
    }

    /// This PC's identity: `%USERPROFILE%` (or the home folder), its short
    /// name and ANSI form, and `COMPUTERNAME`.
    pub fn for_this_pc() -> Self {
        let profile = std::env::var_os("USERPROFILE")
            .map(std::path::PathBuf::from)
            .or_else(dirs::home_dir)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut identity = Self::from_profile(&profile);
        let long = identity.profile_name().map(str::to_string);
        if let Some(long) = long {
            identity.short_name = win::short_name(std::path::Path::new(&profile))
                .filter(|short| !short.eq_ignore_ascii_case(&long));
            identity.ansi_name = win::ansi_bytes(&long).filter(|ansi| ansi != long.as_bytes());
        }
        identity.computer_name = std::env::var("COMPUTERNAME").ok().filter(|n| !n.is_empty());
        identity.steam_login = crate::sys::steam::last_login();
        identity
    }
}

#[cfg(windows)]
mod win {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetShortPathNameW(long_path: *const u16, short_path: *mut u16, length: u32) -> u32;
        fn WideCharToMultiByte(
            code_page: u32,
            flags: u32,
            wide: *const u16,
            wide_len: i32,
            multi: *mut u8,
            multi_len: i32,
            default_char: *const u8,
            used_default: *mut i32,
        ) -> i32;
    }

    /// The ANSI code page (`CP_ACP`).
    const CP_ACP: u32 = 0;
    const MAX_PATH_CHARS: usize = 1024;

    /// The last part of `path`'s 8.3 short form, or `None` when Windows
    /// keeps none (short names off on the volume).
    pub fn short_name(path: &Path) -> Option<String> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut out = vec![0u16; MAX_PATH_CHARS];
        // SAFETY: `wide` is NUL-terminated; `out` is valid for its length.
        let len = unsafe { GetShortPathNameW(wide.as_ptr(), out.as_mut_ptr(), out.len() as u32) };
        let len = usize::try_from(len)
            .ok()
            .filter(|&n| n > 0 && n < out.len())?;
        let short = String::from_utf16_lossy(&out[..len]);
        short
            .rsplit(['\\', '/'])
            .find(|p| !p.is_empty())
            .map(str::to_string)
    }

    /// `name` in the ANSI code page, or `None` when it has no exact form
    /// there.
    pub fn ansi_bytes(name: &str) -> Option<Vec<u8>> {
        let wide: Vec<u16> = name.encode_utf16().collect();
        let wide_len = i32::try_from(wide.len()).ok().filter(|&n| n > 0)?;
        let mut out = vec![0u8; wide.len() * 4];
        let mut used_default = 0i32;
        // SAFETY: both buffers are valid for the lengths passed.
        let len = unsafe {
            WideCharToMultiByte(
                CP_ACP,
                0,
                wide.as_ptr(),
                wide_len,
                out.as_mut_ptr(),
                out.len() as i32,
                std::ptr::null(),
                &mut used_default,
            )
        };
        let len = usize::try_from(len).ok().filter(|&n| n > 0)?;
        (used_default == 0).then(|| out[..len].to_vec())
    }
}

#[cfg(not(windows))]
mod win {
    pub fn short_name(_path: &std::path::Path) -> Option<String> {
        None
    }

    pub fn ansi_bytes(_name: &str) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_name_is_the_last_folder() {
        assert_eq!(
            Identity::from_profile(r"D:\Users\Name").profile_name(),
            Some("Name")
        );
        assert_eq!(
            Identity::from_profile(r"D:\Users\Name\").profile_name(),
            Some("Name")
        );
        assert_eq!(Identity::from_profile(r"C:\").profile_name(), None);
        assert_eq!(Identity::from_profile("").profile_name(), None);
    }

    #[test]
    fn the_home_folder_is_only_a_folder_other_than_users() {
        let home = |p: &str| Identity::from_profile(p).home_folder().map(str::to_string);
        assert_eq!(home(r"E:\Profiles\Jane").as_deref(), Some("Profiles"));
        assert_eq!(home(r"\\server\home\jane\").as_deref(), Some("home"));
        assert_eq!(home(r"D:\Users\Name"), None);
        assert_eq!(home(r"D:\USERS\Name"), None);
        assert_eq!(home(r"E:\Jane"), None);
        assert_eq!(home(r"C:\"), None);
        assert_eq!(home(""), None);
    }

    #[test]
    fn this_pc_has_a_profile_and_no_short_name_equal_to_the_long_one() {
        let identity = Identity::for_this_pc();
        assert!(identity.profile_name().is_some());
        let long = identity.profile_name().unwrap().to_string();
        assert!(
            identity
                .short_name
                .as_deref()
                .is_none_or(|s| !s.eq_ignore_ascii_case(&long))
        );
    }
}
