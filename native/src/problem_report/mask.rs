//! Masks the Windows account in a crash dump a problem report attaches
//! (#934).
//!
//! A dump is binary: a longer replacement would shift every offset after
//! it, so what is hidden is overwritten with as many `x`s instead and the
//! file keeps its length. Hidden, in both the 8-bit and the UTF-16 forms
//! Windows keeps text in, at any offset:
//! - the profile folder's name (and its 8.3 short name) after a `Users`
//!   segment and any run of `\` or `/` (a JSON path doubles them);
//! - the values of the environment variables that name the account, the PC
//!   or the Steam sign-in ([`ACCOUNT_VARIABLES`]);
//! - this PC's name anywhere.
//!
//! Like the text scrub ([`super::scrub`]), the user name is masked only in
//! a path or a variable, never as a bare word (#934's decisions).

use super::identity::Identity;

/// What a masked unit becomes.
const MASK: u8 = b'x';

/// The folder that holds every profile.
const USERS_FOLDER: &str = "users";

/// Environment variables whose values name the account, the PC or the
/// Steam sign-in. Matched in any case.
const ACCOUNT_VARIABLES: [&str; 7] = [
    "USERNAME=",
    "COMPUTERNAME=",
    "USERDOMAIN=",
    "USERDOMAIN_ROAMINGPROFILE=",
    "LOGONSERVER=",
    "SteamUser=",
    "SteamAppUser=",
];

/// A variable's value longer than this is not an environment entry: only
/// this much of it is masked.
const MAX_VALUE_UNITS: usize = 256;

/// How wide a code unit is in the text being searched.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Width {
    /// One byte: UTF-8 or the ANSI code page.
    Narrow,
    /// Two bytes, little-endian: UTF-16.
    Wide,
}

impl Width {
    fn bytes(self) -> usize {
        match self {
            Self::Narrow => 1,
            Self::Wide => 2,
        }
    }

    fn encode(self, text: &str) -> Vec<u16> {
        match self {
            Self::Narrow => text.bytes().map(u16::from).collect(),
            Self::Wide => text.encode_utf16().collect(),
        }
    }
}

/// A dump read as code units of one width, from any byte offset (a UTF-16
/// string need not start at an even one).
struct Units<'a> {
    bytes: &'a mut [u8],
    width: Width,
}

impl Units<'_> {
    fn get(&self, at: usize) -> Option<u16> {
        match self.width {
            Width::Narrow => self.bytes.get(at).map(|&b| u16::from(b)),
            Width::Wide => Some(u16::from_le_bytes([
                *self.bytes.get(at)?,
                *self.bytes.get(at + 1)?,
            ])),
        }
    }

    /// Overwrites the unit at `at` with [`MASK`].
    fn mask(&mut self, at: usize) {
        self.bytes[at] = MASK;
        if self.width == Width::Wide {
            self.bytes[at + 1] = 0;
        }
    }
}

/// `unit` in lower case: any letter for UTF-16, ASCII letters for 8-bit
/// (whose other bytes mean different letters in different code pages).
fn folded(unit: u16, width: Width) -> u32 {
    if width == Width::Wide
        && let Some(c) = char::from_u32(u32::from(unit))
    {
        return c.to_lowercase().next().map_or(u32::from(unit), u32::from);
    }
    if (u16::from(b'A')..=u16::from(b'Z')).contains(&unit) {
        u32::from(unit + 32)
    } else {
        u32::from(unit)
    }
}

/// The offset just past `literal` at `at`, in any case, or `None`.
fn match_literal(units: &Units<'_>, at: usize, literal: &[u16]) -> Option<usize> {
    let step = units.width.bytes();
    let mut pos = at;
    for &want in literal {
        let got = units.get(pos)?;
        if folded(got, units.width) != folded(want, units.width) {
            return None;
        }
        pos += step;
    }
    Some(pos)
}

/// The offset past a run of one or more `\` or `/` at `at`, or `None`.
fn match_separators(units: &Units<'_>, at: usize) -> Option<usize> {
    let step = units.width.bytes();
    let mut pos = at;
    while matches!(units.get(pos), Some(u) if u == u16::from(b'\\') || u == u16::from(b'/')) {
        pos += step;
    }
    (pos > at).then_some(pos)
}

/// Masks `len_units` units from `at`.
fn mask_run(units: &mut Units<'_>, at: usize, len_units: usize) {
    for k in 0..len_units {
        units.mask(at + k * units.width.bytes());
    }
}

/// The patterns a name is searched for in one width: as given, in lower
/// and in upper case (8-bit case folding is ASCII only), plus its ANSI
/// bytes for the narrow width.
fn name_patterns(name: &str, ansi: Option<&[u8]>, width: Width) -> Vec<Vec<u16>> {
    let mut out: Vec<Vec<u16>> = [name.to_string(), name.to_lowercase(), name.to_uppercase()]
        .iter()
        .map(|n| width.encode(n))
        .collect();
    if width == Width::Narrow
        && let Some(ansi) = ansi
    {
        out.push(ansi.iter().map(|&b| u16::from(b)).collect());
    }
    out.sort();
    out.dedup();
    out.retain(|p| !p.is_empty());
    out
}

/// Masks a name in `names` wherever it follows `Users` and a separator
/// run. Returns how many were masked.
fn mask_profile_paths(units: &mut Units<'_>, names: &[Vec<u16>]) -> usize {
    let users = units.width.encode(USERS_FOLDER);
    let step = units.width.bytes();
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        let name_at = match_literal(units, at, &users).and_then(|p| match_separators(units, p));
        let hit = name_at.and_then(|start| {
            names
                .iter()
                .find_map(|n| match_literal(units, start, n).map(|_| (start, n.len())))
        });
        match hit {
            Some((start, len)) => {
                mask_run(units, start, len);
                masked += 1;
                at = start + len * step;
            }
            // One byte on, not one unit: see [`Units`].
            None => at += 1,
        }
    }
    masked
}

/// The number of units in a variable's value at `at`: up to its NUL, a
/// line break or any control character, at most [`MAX_VALUE_UNITS`].
fn value_len(units: &Units<'_>, at: usize) -> usize {
    let step = units.width.bytes();
    (0..MAX_VALUE_UNITS)
        .take_while(|k| units.get(at + k * step).is_some_and(|u| u >= 0x20))
        .count()
}

/// Masks the value of every [`ACCOUNT_VARIABLES`] entry. Returns how many
/// values were masked.
fn mask_account_variables(units: &mut Units<'_>) -> usize {
    let variables: Vec<Vec<u16>> = ACCOUNT_VARIABLES
        .iter()
        .map(|v| units.width.encode(v))
        .collect();
    let step = units.width.bytes();
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        let value_at = variables.iter().find_map(|v| match_literal(units, at, v));
        let len = value_at.map_or(0, |start| value_len(units, start));
        match value_at {
            Some(start) if len > 0 => {
                mask_run(units, start, len);
                masked += 1;
                at = start + len * step;
            }
            _ => at += 1,
        }
    }
    masked
}

/// Masks `literal` wherever it occurs. Returns how many were masked.
fn mask_everywhere(units: &mut Units<'_>, literal: &[u16]) -> usize {
    if literal.is_empty() {
        return 0;
    }
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        match match_literal(units, at, literal) {
            Some(end) => {
                mask_run(units, at, literal.len());
                masked += 1;
                at = end;
            }
            None => at += 1,
        }
    }
    masked
}

/// Masks `identity`'s account in a crash dump's bytes (see the module's
/// comment), keeping the file's length so nothing after a mask moves.
/// Returns how many places were masked.
pub fn mask_bytes(bytes: &mut [u8], identity: &Identity) -> usize {
    let mut masked = 0;
    for width in [Width::Narrow, Width::Wide] {
        let mut units = Units {
            bytes: &mut *bytes,
            width,
        };
        masked += mask_account_variables(&mut units);
        if let Some(pc) = identity.computer_name.as_deref() {
            masked += mask_everywhere(&mut units, &width.encode(pc));
        }
        let mut names = Vec::new();
        if let Some(name) = identity.profile_name() {
            names.extend(name_patterns(name, identity.ansi_name.as_deref(), width));
        }
        if let Some(short) = identity.short_name.as_deref() {
            names.extend(name_patterns(short, None, width));
        }
        // Longest first, so a name that starts like a shorter one is masked whole.
        names.sort_by_key(|n| std::cmp::Reverse(n.len()));
        masked += mask_profile_paths(&mut units, &names);
    }
    masked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity() -> Identity {
        Identity::from_profile(r"D:\Users\Name")
    }

    fn wide(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn a_dump_keeps_its_length_and_loses_the_name_in_narrow_paths() {
        let mut bytes = b"\x00\x01D:\\Users\\name\\AppData\x00tail".to_vec();
        let before = bytes.len();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 1);
        assert_eq!(bytes.len(), before);
        assert_eq!(&bytes, b"\x00\x01D:\\Users\\xxxx\\AppData\x00tail");
    }

    #[test]
    fn a_dump_loses_the_name_in_utf16_paths_at_an_odd_offset() {
        let mut bytes = vec![0xAB];
        bytes.extend(wide("d:/users/NAME/x"));
        assert_eq!(mask_bytes(&mut bytes, &identity()), 1);
        let mut expected = vec![0xAB];
        expected.extend(wide("d:/users/xxxx/x"));
        assert_eq!(bytes, expected);
    }

    #[test]
    fn a_dump_loses_the_name_in_homepath_and_username() {
        let mut bytes = wide("HOMEDRIVE=D:\0HOMEPATH=\\Users\\Name\0USERNAME=name\0");
        assert_eq!(mask_bytes(&mut bytes, &identity()), 2);
        assert_eq!(
            bytes,
            wide("HOMEDRIVE=D:\0HOMEPATH=\\Users\\xxxx\0USERNAME=xxxx\0")
        );
    }

    #[test]
    fn a_json_path_with_doubled_backslashes_is_masked() {
        let mut bytes = br#"{"dir":"C:\\Users\\Name\\AppData"}"#.to_vec();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 1);
        assert_eq!(&bytes, br#"{"dir":"C:\\Users\\xxxx\\AppData"}"#);
    }

    #[test]
    fn a_path_with_no_separator_before_users_is_masked() {
        let mut bytes = b"\x07Users/Name/Downloads/scrim.dem".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 1);
        assert_eq!(&bytes, b"\x07Users/xxxx/Downloads/scrim.dem");
    }

    #[test]
    fn account_pc_and_steam_variables_are_masked_in_both_widths() {
        let block = "COMPUTERNAME=DESK-7\0userdomain=DESK-7\0LOGONSERVER=\\\\DESK-7\0\
                     USERDOMAIN_ROAMINGPROFILE=DESK-7\0SteamUser=login1\0SteamAppUser=login1\0PATH=C:\\x\0";
        let masked = "COMPUTERNAME=xxxxxx\0userdomain=xxxxxx\0LOGONSERVER=xxxxxxxx\0\
                      USERDOMAIN_ROAMINGPROFILE=xxxxxx\0SteamUser=xxxxxx\0SteamAppUser=xxxxxx\0PATH=C:\\x\0";
        let mut narrow = block.as_bytes().to_vec();
        assert_eq!(mask_bytes(&mut narrow, &Identity::default()), 6);
        assert_eq!(narrow, masked.as_bytes());
        let mut utf16 = wide(block);
        assert_eq!(mask_bytes(&mut utf16, &Identity::default()), 6);
        assert_eq!(utf16, wide(masked));
    }

    #[test]
    fn the_pc_name_is_masked_anywhere() {
        let ident = Identity {
            computer_name: Some("DESK-7".to_string()),
            ..identity()
        };
        let mut bytes = b"host desk-7 up".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &ident), 1);
        assert_eq!(&bytes, b"host xxxxxx up");
    }

    #[test]
    fn the_short_name_is_masked() {
        let ident = Identity {
            short_name: Some("NAMESO~1".to_string()),
            ..Identity::from_profile(r"C:\Users\Name Someone")
        };
        let mut bytes = wide(r"C:\Users\NAMESO~1\AppData\Local\Temp");
        assert_eq!(mask_bytes(&mut bytes, &ident), 1);
        assert_eq!(bytes, wide(r"C:\Users\xxxxxxxx\AppData\Local\Temp"));
    }

    #[test]
    fn a_non_ascii_name_is_masked_in_its_ansi_form_and_in_utf16_any_case() {
        let ident = Identity {
            ansi_name: Some(b"Jos\xE9".to_vec()),
            ..Identity::from_profile(r"C:\Users\José")
        };
        let mut ansi = b"C:\\Users\\Jos\xE9\\x".to_vec();
        assert_eq!(mask_bytes(&mut ansi, &ident), 1);
        assert_eq!(&ansi, b"C:\\Users\\xxxx\\x");
        let mut upper = wide(r"C:\USERS\JOSÉ\x");
        assert_eq!(mask_bytes(&mut upper, &ident), 1);
        assert_eq!(upper, wide(r"C:\USERS\xxxx\x"));
    }

    #[test]
    fn the_name_as_a_bare_word_is_kept() {
        let mut bytes = b"spray name_teamwork.png".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 0);
        assert_eq!(&bytes, b"spray name_teamwork.png");
    }

    #[test]
    fn a_dump_without_the_profile_is_untouched() {
        let mut bytes = b"D:\\Users\\Public\\x".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 0);
        assert_eq!(&bytes, b"D:\\Users\\Public\\x");
    }
}
