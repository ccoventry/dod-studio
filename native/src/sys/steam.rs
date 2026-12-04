//! Whether Steam is running and signed in, checked before DoD Studio starts
//! the game.
//!
//! `hl.exe` started with Steam closed exits straight away with its own
//! "Failed to initalize authentication interface. Exiting..." box, and on
//! Anniversary a `!m_bMounted` assert from `filesystem_stdio.dll` on the way
//! out (both seen 2026-09-29). Steam records its own state in the registry:
//! `HKCU\Software\Valve\Steam\ActiveProcess` holds `pid` (Steam's process)
//! and `ActiveUser` (the signed-in account's id, 0 while nobody is signed in,
//! including while Steam is still starting). Whether that account owns the
//! game is not recorded anywhere readable, so that can only be reported after
//! a launch fails.

use std::path::PathBuf;
use std::process::Command;

const STEAM_KEY: &str = r"HKCU\Software\Valve\Steam";
const ACTIVE_PROCESS_KEY: &str = r"HKCU\Software\Valve\Steam\ActiveProcess";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SteamState {
    /// No `steam.exe` process.
    NotRunning,
    /// Steam is up, but no account is signed in yet.
    SignedOut,
    Ready,
}

impl SteamState {
    pub fn as_str(self) -> &'static str {
        match self {
            SteamState::NotRunning => "not_running",
            SteamState::SignedOut => "signed_out",
            SteamState::Ready => "ready",
        }
    }
}

/// Steam's state right now.
pub fn state() -> SteamState {
    if !super::process::is_running(&["steam.exe"]) {
        return SteamState::NotRunning;
    }
    let active_user = reg_value(ACTIVE_PROCESS_KEY, "ActiveUser").and_then(|v| parse_dword(&v));
    match active_user {
        Some(0) => SteamState::SignedOut,
        // No value at all is an unusual Steam, not a reason to refuse a launch.
        _ => SteamState::Ready,
    }
}

/// Where Steam is installed, as Steam itself recorded it.
pub fn steam_exe() -> Option<PathBuf> {
    let exe = PathBuf::from(reg_value(STEAM_KEY, "SteamExe")?);
    exe.is_file().then_some(exe)
}

/// Steam's own folder, as Steam recorded it: `SteamPath`, else the folder of
/// `SteamExe` (#931).
pub fn steam_dir() -> Option<PathBuf> {
    reg_value(STEAM_KEY, "SteamPath")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(|| steam_exe()?.parent().map(PathBuf::from))
}

/// The language Steam runs in (`english`, `french`…), lowercased: the one
/// VGUI2 picks a game's `resource\<game>_<language>.txt` by (#925).
pub fn steam_language() -> Option<String> {
    reg_value(STEAM_KEY, "Language")
        .map(|l| l.trim().to_ascii_lowercase())
        .filter(|l| !l.is_empty())
}

/// The Steam account names this PC remembers, as a problem report hides
/// them (#1621): the one signed in last (`AutoLoginUser`) and every
/// `AccountName` in `config\loginusers.vdf`, each once. Empty without Steam.
pub fn remembered_accounts() -> Vec<String> {
    let loginusers = steam_dir().and_then(|dir| read_loginusers(&dir));
    accounts_from(reg_value(STEAM_KEY, "AutoLoginUser"), loginusers.as_deref())
}

/// The biggest `loginusers.vdf` read: a few accounts take a few KB.
const MAX_LOGINUSERS_BYTES: u64 = 1024 * 1024;

/// `<Steam>\config\loginusers.vdf` as text, or `None` when it is missing
/// or too big. A byte that is not UTF-8 (an old persona name in another
/// code page) becomes `�` rather than losing every account in the file.
fn read_loginusers(steam_dir: &std::path::Path) -> Option<String> {
    let path = steam_dir.join("config").join("loginusers.vdf");
    let len = std::fs::metadata(&path).ok()?.len();
    if len > MAX_LOGINUSERS_BYTES {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The account names in `auto_login` and in a `loginusers.vdf`'s text,
/// each once (any case), in that order.
fn accounts_from(auto_login: Option<String>, loginusers: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let listed = loginusers.into_iter().flat_map(account_names);
    for name in auto_login.into_iter().chain(listed) {
        let name = name.trim().to_string();
        if !name.is_empty() && !out.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            out.push(name);
        }
    }
    out
}

/// A token of Steam's KeyValues text (`loginusers.vdf`).
#[derive(Debug, PartialEq, Eq)]
enum VdfToken {
    /// A quoted string, with `\"` and `\\` read as the character escaped.
    Text(String),
    Open,
    Close,
}

/// `vdf` as tokens. Line breaks mean nothing, so a file on one line or
/// with a value on the line after its key reads the same; a quote escaped
/// inside a profile name (`six\" tall`) does not end its string, so it
/// cannot shift every token after it. An unclosed string ends the text.
fn vdf_tokens(vdf: &str) -> Vec<VdfToken> {
    let mut tokens = Vec::new();
    let mut chars = vdf.chars();
    while let Some(c) = chars.next() {
        match c {
            '{' => tokens.push(VdfToken::Open),
            '}' => tokens.push(VdfToken::Close),
            '"' => {
                let mut text = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => text.extend(chars.next()),
                        _ => text.push(c),
                    }
                }
                tokens.push(VdfToken::Text(text));
            }
            _ => {}
        }
    }
    tokens
}

/// How deep an account's keys sit in `loginusers.vdf`: inside `"users"`
/// and the account's own block.
const ACCOUNT_DEPTH: usize = 2;

/// The value of every `"AccountName"` key at the account level of a
/// `loginusers.vdf`. Keys and values pair up in order (a key followed by
/// `{` opens a block and has no value), so a profile named `AccountName`
/// is a value, never a key.
fn account_names(vdf: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut key: Option<String> = None;
    for token in vdf_tokens(vdf) {
        match token {
            VdfToken::Open => {
                depth += 1;
                key = None;
            }
            VdfToken::Close => {
                depth = depth.saturating_sub(1);
                key = None;
            }
            VdfToken::Text(text) => match key.take() {
                None => key = Some(text),
                Some(k) => {
                    if depth == ACCOUNT_DEPTH && k.eq_ignore_ascii_case("AccountName") {
                        out.push(text);
                    }
                }
            },
        }
    }
    out
}

/// One value from `reg query`, as text. No new dependency for a few reads.
fn reg_value(key: &str, name: &str) -> Option<String> {
    let mut cmd = Command::new("reg");
    cmd.args(["query", key, "/v", name]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse_reg_query(&String::from_utf8_lossy(&out.stdout), name)
}

/// The data of `name` in `reg query` output: a line of name, type and data
/// separated by runs of spaces (the data may itself contain spaces).
fn parse_reg_query(output: &str, name: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let line = line.trim();
        let rest = line.strip_prefix(name)?.trim_start();
        let (kind, data) = rest.split_once(char::is_whitespace)?;
        kind.starts_with("REG_").then(|| data.trim().to_string())
    })
}

/// `0x1a2b` (how `reg query` prints a REG_DWORD) as a number.
fn parse_dword(data: &str) -> Option<u64> {
    u64::from_str_radix(data.strip_prefix("0x")?, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACTIVE_PROCESS: &str = "\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\\ActiveProcess\r\n    ActiveUser    REG_DWORD    0x1f2e3d\r\n\r\n";
    const STEAM: &str = "\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\r\n    SteamExe    REG_SZ    c:/program files (x86)/steam/steam.exe\r\n\r\n";

    #[test]
    fn reads_a_dword_and_a_path_with_spaces() {
        let user = parse_reg_query(ACTIVE_PROCESS, "ActiveUser").unwrap();
        assert_eq!(parse_dword(&user), Some(0x1f2e3d));
        assert_eq!(
            parse_reg_query(STEAM, "SteamExe").as_deref(),
            Some("c:/program files (x86)/steam/steam.exe")
        );
    }

    #[test]
    fn signed_out_reads_as_zero_and_other_names_are_not_matched() {
        let signed_out = ACTIVE_PROCESS.replace("0x1f2e3d", "0x0");
        assert_eq!(
            parse_reg_query(&signed_out, "ActiveUser").and_then(|v| parse_dword(&v)),
            Some(0)
        );
        assert_eq!(parse_reg_query(ACTIVE_PROCESS, "Active"), None);
        assert_eq!(parse_reg_query(ACTIVE_PROCESS, "pid"), None);
    }

    const LOGINUSERS: &str = "\"users\"\n{\n\t\"76561190000000001\"\n\t{\n\t\t\"AccountName\"\t\t\"frag.lord_77\"\n\t\t\"PersonaName\"\t\t\"Frag Lord\"\n\t}\n\t\"76561190000000002\"\n\t{\n\t\t\"accountname\"\t\t\"other_login\"\n\t}\n}\n";

    #[test]
    fn every_remembered_account_is_listed_once() {
        assert_eq!(
            accounts_from(Some("Frag.Lord_77".to_string()), Some(LOGINUSERS)),
            ["Frag.Lord_77", "other_login"]
        );
        assert_eq!(
            accounts_from(None, Some(LOGINUSERS)),
            ["frag.lord_77", "other_login"]
        );
    }

    #[test]
    fn no_steam_or_a_signed_out_steam_remembers_no_account() {
        assert!(accounts_from(None, None).is_empty());
        assert!(accounts_from(Some("  ".to_string()), Some("garbage \"x")).is_empty());
        // A key no Steam ever writes reads as nothing (and `reg` runs
        // without a window: CREATE_NO_WINDOW).
        assert_eq!(
            reg_value(
                r"HKCU\Software\DodStudioTest1621\NoSuchKey",
                "AutoLoginUser"
            ),
            None
        );
        let empty = crate::test_support::Scratch::new("steam_no_loginusers");
        assert_eq!(read_loginusers(empty.path()), None);
    }

    #[test]
    fn a_loginusers_file_on_disk_is_read() {
        let dir = crate::test_support::Scratch::new("steam_loginusers");
        std::fs::create_dir_all(dir.path().join("config")).unwrap();
        std::fs::write(dir.path().join("config").join("loginusers.vdf"), LOGINUSERS).unwrap();
        let read = read_loginusers(dir.path());
        assert_eq!(
            account_names(&read.unwrap()),
            ["frag.lord_77", "other_login"]
        );
    }

    #[test]
    fn a_loginusers_file_with_a_byte_that_is_not_utf8_still_gives_its_accounts() {
        let dir = crate::test_support::Scratch::new("steam_loginusers_ansi");
        std::fs::create_dir_all(dir.path().join("config")).unwrap();
        let mut bytes = LOGINUSERS.replace("Frag Lord", "Ren\u{1}").into_bytes();
        let at = bytes.iter().position(|&b| b == 1).unwrap();
        bytes[at] = 0xE9;
        std::fs::write(dir.path().join("config").join("loginusers.vdf"), bytes).unwrap();
        let read = read_loginusers(dir.path()).unwrap();
        assert_eq!(account_names(&read), ["frag.lord_77", "other_login"]);
    }

    #[test]
    fn a_loginusers_file_on_one_line_or_with_values_on_the_next_line_gives_its_accounts() {
        let one_line = r#""users" { "1" { "AccountName" "frag.lord_77" "PersonaName" "x" } "2" { "AccountName" "other_login" } }"#;
        assert_eq!(account_names(one_line), ["frag.lord_77", "other_login"]);
        let next_line = "\"users\"\n{\n\"1\"\n{\n\"AccountName\"\n\t\t\"frag.lord_77\"\n}\n}\n";
        assert_eq!(account_names(next_line), ["frag.lord_77"]);
    }

    /// A `loginusers.vdf` of three accounts whose first profile name is
    /// `persona`, as Steam's KeyValues text writes it.
    fn three_accounts(persona: &str) -> String {
        format!(
            "\"users\"\n{{\n\t\"1\"\n\t{{\n\t\t\"AccountName\"\t\t\"first_login\"\n\t\t\"PersonaName\"\t\t\"{persona}\"\n\t\t\"MostRecent\"\t\t\"1\"\n\t}}\n\t\"2\"\n\t{{\n\t\t\"AccountName\"\t\t\"second_login\"\n\t}}\n\t\"3\"\n\t{{\n\t\t\"AccountName\"\t\t\"third_login\"\n\t}}\n}}\n"
        )
    }

    #[test]
    fn an_escaped_quote_or_backslash_in_a_profile_name_loses_no_account() {
        for persona in [r#"six\" tall"#, r#"the \"boss\""#, r"ends in \\"] {
            assert_eq!(
                account_names(&three_accounts(persona)),
                ["first_login", "second_login", "third_login"],
                "{persona}"
            );
        }
    }

    #[test]
    fn a_profile_named_account_name_is_a_value_not_a_key() {
        assert_eq!(
            account_names(&three_accounts("AccountName")),
            ["first_login", "second_login", "third_login"]
        );
    }

    #[test]
    fn an_account_name_key_outside_an_accounts_block_is_not_an_account() {
        let vdf = r#""users" { "AccountName" "top_level" "1" { "AccountName" "first_login" "x" { "AccountName" "too_deep" } } }"#;
        assert_eq!(account_names(vdf), ["first_login"]);
    }
}
