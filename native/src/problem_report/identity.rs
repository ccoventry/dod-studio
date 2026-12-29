//! Who a problem report hides (#934): the Windows profile folder and the
//! other spellings of its name that a log or a crash dump can hold.

/// The folder that holds every profile, as a path segment (any case).
pub const USERS_FOLDER: &str = "users";

/// URL-encoded `\` and `/`, as a log or a dump can hold a path (any case).
pub const ENCODED_SEPARATORS: [&str; 2] = ["%5c", "%2f"];

/// `name` URL-encoded as a web address holds it (`Jane%20Someone`): every
/// byte other than an ASCII letter, digit, `-`, `.`, `_` or `~` as `%XX`.
/// `None` when that is the name itself.
pub fn percent_encoded(name: &str) -> Option<String> {
    let mut out = String::with_capacity(name.len());
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    (out != name).then_some(out)
}

/// `name` as a tool that flattens a path into one folder name writes it,
/// every character other than a letter or a digit as `-`
/// (`john.smith` becomes `john-smith`).
pub fn flattened(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect()
}

/// One of this PC's environment variables.
#[derive(Clone, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub value: String,
    /// The value in the 8-bit ANSI code page, when it differs from its UTF-8
    /// bytes.
    pub ansi_value: Option<Vec<u8>>,
}

/// The environment variables Studio has. Any can hold a password, so they are
/// never printed.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Variables(Vec<Variable>);

impl Variables {
    pub fn iter(&self) -> impl Iterator<Item = &Variable> {
        self.0.iter()
    }

    /// Those of this process.
    fn of_this_process() -> Self {
        let text = |s: std::ffi::OsString| s.to_string_lossy().into_owned();
        std::env::vars_os()
            .map(|(name, value)| (text(name), text(value)))
            .collect()
    }
}

impl FromIterator<Variable> for Variables {
    fn from_iter<T: IntoIterator<Item = Variable>>(variables: T) -> Self {
        Self(variables.into_iter().collect())
    }
}

impl FromIterator<(String, String)> for Variables {
    fn from_iter<T: IntoIterator<Item = (String, String)>>(variables: T) -> Self {
        let variable = |(name, value): (String, String)| Variable {
            ansi_value: ansi_form(&value),
            name,
            value,
        };
        variables.into_iter().map(variable).collect()
    }
}

impl std::fmt::Debug for Variables {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Variables({} hidden)", self.0.len())
    }
}

/// `text` in the 8-bit ANSI code page, when it has a form there that differs
/// from its UTF-8 bytes.
fn ansi_form(text: &str) -> Option<Vec<u8>> {
    win::ansi_bytes(text).filter(|ansi| ansi != text.as_bytes())
}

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
    /// The account's name (`USERNAME`), which stays the old one when the
    /// account is renamed or its folder was made under another name.
    pub account_name: Option<String>,
    /// This PC's name (`COMPUTERNAME`): a crash dump's memory holds it in
    /// more places than its environment block.
    pub computer_name: Option<String>,
    /// The Steam accounts this PC remembers (Steam's `AutoLoginUser` and
    /// every `AccountName` in `config\loginusers.vdf`): the game's memory
    /// holds the one signed in when it ran outside the `SteamUser=`
    /// variable too, and that need not be the one signed in now (#1621).
    pub steam_logins: Vec<String>,
    /// The 8.3 short name of the folder the profile sits in when it is not
    /// `Users` (`USERPR~1` for `E:\UserProfiles\<name>`), as `%TEMP%` often
    /// writes it; `None` when it has none or it is the same as the long one.
    pub home_short: Option<String>,
    /// That folder's name in the 8-bit ANSI code page, when it differs from
    /// its UTF-8 bytes (a non-ASCII folder). Only crash dumps use it.
    pub home_ansi: Option<Vec<u8>>,
    /// The environment variables Studio has: a game gets them from Studio, so
    /// a crash dump can hold their values. Only crash dumps are searched for
    /// them.
    pub variables: Variables,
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

    /// The drive a profile kept right on it sits on (`E:` for `E:\<name>`),
    /// so a crash dump hides the name after it (#1621); `None` otherwise.
    pub fn profile_drive(&self) -> Option<&str> {
        let parts: Vec<&str> = self
            .profile
            .split(['\\', '/'])
            .filter(|p| !p.is_empty())
            .collect();
        match parts.as_slice() {
            [drive, _] if drive.ends_with(':') => Some(drive),
            _ => None,
        }
    }

    /// The other forms a profile right on a drive takes its drive in: the
    /// one-letter folder of MSYS, WSL and Cygwin (`e` in `/e/`, `/mnt/e/`),
    /// URL-encoded (`E%3A`), and the drive's admin share (`\\PC\e$\`);
    /// empty for any other profile (#1621).
    pub fn profile_drive_leads(&self) -> Vec<String> {
        let Some(letter) = self.profile_drive().and_then(|d| d.strip_suffix(':')) else {
            return Vec::new();
        };
        vec![
            letter.to_string(),
            format!("{letter}%3A"),
            format!("{letter}$"),
        ]
    }

    /// How a flattened path starts at a profile right on a drive (`E--`
    /// for `E:\`), or `None` for any other profile.
    pub fn profile_drive_flattened(&self) -> Option<String> {
        let letter = self.profile_drive()?.strip_suffix(':')?;
        Some(format!("{letter}--"))
    }

    /// This PC's identity: `%USERPROFILE%` (or the home folder), its short
    /// name and ANSI form, those of the folder it sits in, `COMPUTERNAME`
    /// and the Steam accounts it remembers. Starts `reg.exe` and reads
    /// Steam's files: call it off the window's thread.
    pub fn for_this_pc() -> Self {
        let profile = std::env::var_os("USERPROFILE")
            .map(std::path::PathBuf::from)
            .or_else(dirs::home_dir)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut identity = Self::from_profile(&profile);
        identity.take_short_path(win::short_path(std::path::Path::new(&profile)).as_deref());
        identity.ansi_name = identity.profile_name().and_then(ansi_form);
        identity.home_ansi = identity.home_folder().and_then(ansi_form);
        identity.account_name = std::env::var("USERNAME").ok().filter(|n| !n.is_empty());
        identity.computer_name = std::env::var("COMPUTERNAME").ok().filter(|n| !n.is_empty());
        identity.steam_logins = crate::sys::steam::remembered_accounts();
        identity.variables = Variables::of_this_process();
        identity
    }

    /// Takes the profile's and its folder's 8.3 short names from the
    /// profile's short path, each only where it differs from the long one.
    fn take_short_path(&mut self, short_path: Option<&str>) {
        let parts: Vec<&str> = short_path
            .unwrap_or_default()
            .split(['\\', '/'])
            .filter(|p| !p.is_empty())
            .collect();
        let differing = |short: Option<&&str>, long: Option<&str>| {
            short
                .filter(|s| long.is_some_and(|l| !s.eq_ignore_ascii_case(l)))
                .map(|s| s.to_string())
        };
        self.short_name = differing(parts.last(), self.profile_name());
        let above = parts.len().checked_sub(2).and_then(|i| parts.get(i));
        self.home_short = differing(above, self.home_folder());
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

    /// `path`'s 8.3 short form, or `None` when Windows can't give one
    /// (where short names are off it gives the long path back).
    pub fn short_path(path: &Path) -> Option<String> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut out = vec![0u16; MAX_PATH_CHARS];
        // SAFETY: `wide` is NUL-terminated; `out` is valid for its length.
        let len = unsafe { GetShortPathNameW(wide.as_ptr(), out.as_mut_ptr(), out.len() as u32) };
        let len = usize::try_from(len)
            .ok()
            .filter(|&n| n > 0 && n < out.len())?;
        Some(String::from_utf16_lossy(&out[..len]))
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
    pub fn short_path(_path: &std::path::Path) -> Option<String> {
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
    fn short_names_are_taken_only_where_they_differ() {
        let mut identity = Identity::from_profile(r"E:\UserProfiles\Jane Someone");
        identity.take_short_path(Some(r"E:\USERPR~1\JANESO~1"));
        assert_eq!(identity.short_name.as_deref(), Some("JANESO~1"));
        assert_eq!(identity.home_short.as_deref(), Some("USERPR~1"));
        let mut identity = Identity::from_profile(r"D:\Users\Name");
        identity.take_short_path(Some(r"D:\Users\NAME"));
        assert_eq!((identity.short_name, identity.home_short), (None, None));
        let mut identity = Identity::from_profile(r"D:\Users\Name");
        identity.take_short_path(None);
        assert_eq!((identity.short_name, identity.home_short), (None, None));
    }

    #[test]
    fn only_a_profile_right_on_a_drive_has_a_profile_drive() {
        assert_eq!(
            Identity::from_profile(r"E:\Jane").profile_drive(),
            Some("E:")
        );
        assert_eq!(
            Identity::from_profile(r"E:\Jane\").profile_drive(),
            Some("E:")
        );
        assert_eq!(
            Identity::from_profile(r"E:\Profiles\Jane").profile_drive(),
            None
        );
        assert_eq!(
            Identity::from_profile(r"\\server\jane").profile_drive(),
            None
        );
        let on_drive = Identity::from_profile(r"E:\Jane");
        assert_eq!(on_drive.profile_drive_leads(), ["E", "E%3A", "E$"]);
        assert_eq!(on_drive.profile_drive_flattened().as_deref(), Some("E--"));
        let under_users = Identity::from_profile(r"D:\Users\Name");
        assert!(under_users.profile_drive_leads().is_empty());
        assert_eq!(under_users.profile_drive_flattened(), None);
    }

    #[test]
    fn a_name_is_percent_encoded_and_flattened_as_tools_write_it() {
        assert_eq!(
            percent_encoded("Jane Someone").as_deref(),
            Some("Jane%20Someone")
        );
        assert_eq!(percent_encoded("José").as_deref(), Some("Jos%C3%A9"));
        assert_eq!(percent_encoded("john.smith_2~"), None);
        assert_eq!(flattened("john.smith"), "john-smith");
        assert_eq!(flattened("Jane Someone"), "Jane-Someone");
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
        assert!(identity.variables.iter().next().is_some());
        let long = identity.profile_name().unwrap().to_string();
        assert!(
            identity
                .short_name
                .as_deref()
                .is_none_or(|s| !s.eq_ignore_ascii_case(&long))
        );
    }

    #[test]
    fn a_printed_identity_shows_no_variable() {
        let variables = [("CHAT_TOKEN".to_string(), "q7Rt2mZx9LbW".to_string())];
        let identity = Identity {
            variables: variables.into_iter().collect(),
            ..Identity::from_profile(r"D:\Users\Name")
        };
        let printed = format!("{identity:?}");
        assert!(printed.contains("1 hidden"));
        assert!(!printed.contains("q7Rt2mZx9LbW") && !printed.contains("CHAT_TOKEN"));
    }
}
