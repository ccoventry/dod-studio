//! Masks the Windows account in a crash dump a problem report attaches
//! (#934).
//!
//! A dump is binary: a longer replacement would shift every offset after
//! it, so what is hidden is overwritten with as many `x`s instead and the
//! file keeps its length. Hidden, in both the 8-bit and the UTF-16 forms
//! Windows keeps text in, at any offset:
//! - the profile folder's name (and its 8.3 short name) after a `Users`
//!   segment, or after the folder a profile kept elsewhere sits in
//!   (`E:\Profiles\<name>`), and any run of `\`, `/` or URL-encoded `%5C`
//!   / `%2F` (a JSON path doubles them), or flattened into one folder name
//!   (`c--Users-<name>-`);
//! - the values of the environment variables that name the account, the PC
//!   or the Steam sign-in ([`ACCOUNT_VARIABLES`]);
//! - this PC's name and the Steam sign-in as words of their own, when they
//!   are long enough not to turn up by chance ([`MIN_BARE_WORD_CHARS`]); a
//!   shorter PC name only as a share's host (`\\PC\share`).
//!
//! Like the text scrub ([`super::scrub`]), the user name is masked only in
//! a path or a variable, never as a bare word (#934's decisions). A PC name
//! or sign-in glued to an ASCII letter, digit, `-` or `_` is not a word of
//! its own and stays (#1621: the dialog's privacy line says so).

use super::identity::{Identity, USERS_FOLDER};

/// What a masked unit becomes.
const MASK: u8 = b'x';

/// The shortest PC name or Steam sign-in masked as a bare word. A short or
/// everyday name (`PC`, `GAME`, `STEAM`) turns up inside module names and
/// code bytes, and masking it there would spoil the dump for nothing;
/// Windows' own names (`DESKTOP-A1B2C3D`) are longer.
const MIN_BARE_WORD_CHARS: usize = 6;

/// URL-encoded `\` and `/`.
const ENCODED_SEPARATORS: [&str; 2] = ["%5c", "%2f"];

/// Environment variables whose values name the account, the PC or the
/// Steam sign-in. Matched in any case.
const ACCOUNT_VARIABLES: [&str; 9] = [
    "USERNAME=",
    "COMPUTERNAME=",
    "USERDOMAIN=",
    "USERDOMAIN_ROAMINGPROFILE=",
    "USERDNSDOMAIN=",
    "LOGONSERVER=",
    "CLIENTNAME=",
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
    // ASCII first: most of a dump's units, and Unicode case folding on
    // each of them made a 25 MB dump's UTF-16 passes take over a second.
    if width == Width::Wide
        && unit >= 0x80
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

/// Whether the unit at `at` is `ch`.
fn unit_is(units: &Units<'_>, at: usize, ch: u8) -> bool {
    units.get(at) == Some(u16::from(ch))
}

/// The offset past one `\`, `/`, `%5C` or `%2F` at `at`, or `None`.
fn match_separator(units: &Units<'_>, at: usize, encoded: &[Vec<u16>]) -> Option<usize> {
    if unit_is(units, at, b'\\') || unit_is(units, at, b'/') {
        return Some(at + units.width.bytes());
    }
    encoded.iter().find_map(|e| match_literal(units, at, e))
}

/// The offset past a run of one or more separators at `at`, or `None`.
fn match_separators(units: &Units<'_>, at: usize, encoded: &[Vec<u16>]) -> Option<usize> {
    let mut pos = at;
    while let Some(next) = match_separator(units, pos, encoded) {
        pos = next;
    }
    (pos > at).then_some(pos)
}

/// The offset past the `-` that ends `folder` (which runs from `at` to
/// `end`) in a path flattened into one folder name (`c--Users-<name>-`),
/// or `None`.
fn match_flattened(units: &Units<'_>, at: usize, end: usize) -> Option<usize> {
    let step = units.width.bytes();
    let after_dash = at
        .checked_sub(step)
        .is_some_and(|b| unit_is(units, b, b'-'));
    let single = unit_is(units, end, b'-') && !unit_is(units, end + step, b'-');
    (after_dash && single).then_some(end + step)
}

/// The offset where a profile name starts when one of the `folders` (each
/// encoded, `Users` and any folder a profile is kept in) and its
/// separators start at `at`, or `None`.
fn match_profile_lead(
    units: &Units<'_>,
    at: usize,
    folders: &[Vec<u16>],
    encoded: &[Vec<u16>],
) -> Option<usize> {
    folders.iter().find_map(|folder| {
        let end = match_literal(units, at, folder)?;
        match_separators(units, end, encoded).or_else(|| match_flattened(units, at, end))
    })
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

/// How often a pass over a dump reports how far it is.
const PROGRESS_STEP_BYTES: usize = 1024 * 1024;

/// Reports how far a pass over a dump is, at most every
/// [`PROGRESS_STEP_BYTES`].
struct Ticker<'a> {
    progress: &'a mut dyn FnMut(f64),
    /// Which pass this is, of [`MASK_PASSES`].
    pass: usize,
    len: f64,
    next: usize,
}

impl<'a> Ticker<'a> {
    fn new(progress: &'a mut dyn FnMut(f64), pass: usize, len: usize) -> Self {
        Self {
            progress,
            pass,
            len: len.max(1) as f64,
            next: 0,
        }
    }

    fn at(&mut self, at: usize) {
        if at >= self.next {
            (self.progress)((self.pass as f64 + at as f64 / self.len) / MASK_PASSES as f64);
            self.next = at + PROGRESS_STEP_BYTES;
        }
    }
}

/// Masks a name in `names` wherever it follows `Users` (or `home_folder`,
/// the folder a profile kept elsewhere sits in) and a separator run.
/// Returns how many were masked.
fn mask_profile_paths(
    units: &mut Units<'_>,
    names: &[Vec<u16>],
    home_folder: Option<&str>,
    ticker: &mut Ticker<'_>,
) -> usize {
    let width = units.width;
    let folders: Vec<Vec<u16>> = std::iter::once(USERS_FOLDER)
        .chain(home_folder)
        .map(|f| width.encode(f))
        .collect();
    let encoded: Vec<Vec<u16>> = ENCODED_SEPARATORS.iter().map(|e| width.encode(e)).collect();
    let step = width.bytes();
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        ticker.at(at);
        let name_at = match_profile_lead(units, at, &folders, &encoded);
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
fn mask_account_variables(units: &mut Units<'_>, ticker: &mut Ticker<'_>) -> usize {
    let width = units.width;
    let variables: Vec<Vec<u16>> = ACCOUNT_VARIABLES.iter().map(|v| width.encode(v)).collect();
    // The variables start with few letters: most offsets are passed over
    // on their first unit alone.
    let firsts: Vec<u32> = variables
        .iter()
        .filter_map(|v| v.first().map(|&u| folded(u, width)))
        .collect();
    let step = width.bytes();
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        ticker.at(at);
        let starts_one = units
            .get(at)
            .is_some_and(|u| firsts.contains(&folded(u, width)));
        if !starts_one {
            at += 1;
            continue;
        }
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

/// Whether `unit` can be part of a PC name: an ASCII letter or digit, `-`
/// or `_` (Windows keeps PC names to these). Only ASCII counts: binary read
/// as UTF-16 is full of letters from other scripts, which would hide a real
/// PC name standing next to one.
fn is_name_unit(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Whether the match from `at` to `end` stands as a word of its own.
fn is_whole_word(units: &Units<'_>, at: usize, end: usize) -> bool {
    let width = units.width;
    let before = at
        .checked_sub(width.bytes())
        .and_then(|b| units.get(b))
        .is_some_and(is_name_unit);
    let after = units.get(end).is_some_and(is_name_unit);
    !before && !after
}

/// Where a word is masked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WordPlace {
    /// Wherever it stands as a word of its own.
    Anywhere,
    /// Only as a share's host, after two separators (`\\PC\share`,
    /// `//PC/share`): a name too short to mask everywhere.
    ShareHost,
}

/// The word, in the given width, and where it is masked.
struct Word {
    units: Vec<u16>,
    place: WordPlace,
}

impl Word {
    /// `name` masked anywhere when it is long enough not to turn up by
    /// chance ([`MIN_BARE_WORD_CHARS`]), else only as a share's host when
    /// `short_as_host`, else not at all.
    fn for_name(name: &str, width: Width, short_as_host: bool) -> Option<Self> {
        let place = if name.chars().count() >= MIN_BARE_WORD_CHARS {
            WordPlace::Anywhere
        } else if short_as_host {
            WordPlace::ShareHost
        } else {
            return None;
        };
        let units = width.encode(name);
        (!units.is_empty()).then_some(Self { units, place })
    }
}

/// Whether the two units before `at` are separators (`\\` or `//`).
fn after_two_separators(units: &Units<'_>, at: usize) -> bool {
    let step = units.width.bytes();
    let is_sep = |b: usize| unit_is(units, b, b'\\') || unit_is(units, b, b'/');
    at.checked_sub(2 * step)
        .is_some_and(|b| is_sep(b) && is_sep(b + step))
}

/// Masks each of `words` wherever it stands as a word of its own, in the
/// place it is masked in. Returns how many were masked.
fn mask_words(units: &mut Units<'_>, words: &[Word], ticker: &mut Ticker<'_>) -> usize {
    if words.is_empty() {
        return 0;
    }
    let mut masked = 0;
    let mut at = 0;
    while at < units.bytes.len() {
        ticker.at(at);
        let hit = words.iter().find_map(|w| {
            let end = match_literal(units, at, &w.units)?;
            let placed = w.place == WordPlace::Anywhere || after_two_separators(units, at);
            (placed && is_whole_word(units, at, end)).then_some((end, w.units.len()))
        });
        match hit {
            Some((end, len)) => {
                mask_run(units, at, len);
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
    mask_bytes_with_progress(bytes, identity, &mut |_| {})
}

/// The passes [`mask_bytes_with_progress`] makes over a dump: three per
/// code-unit width.
const MASK_PASSES: usize = 6;

/// [`mask_bytes`], calling `progress` with the share done (0 to 1) every
/// [`PROGRESS_STEP_BYTES`] of each pass and at the end: a 25 MB dump takes
/// about 2 s in a release build, and a report's progress bar should move
/// meanwhile.
pub fn mask_bytes_with_progress(
    bytes: &mut [u8],
    identity: &Identity,
    progress: &mut dyn FnMut(f64),
) -> usize {
    let len = bytes.len();
    let mut masked = 0;
    let mut pass = 0usize;
    for width in [Width::Narrow, Width::Wide] {
        let mut units = Units {
            bytes: &mut *bytes,
            width,
        };
        masked += mask_account_variables(&mut units, &mut Ticker::new(&mut *progress, pass, len));
        pass += 1;
        let words: Vec<Word> = [
            (identity.computer_name.as_deref(), true),
            (identity.steam_login.as_deref(), false),
        ]
        .into_iter()
        .filter_map(|(name, short_as_host)| Word::for_name(name?, width, short_as_host))
        .collect();
        masked += mask_words(
            &mut units,
            &words,
            &mut Ticker::new(&mut *progress, pass, len),
        );
        pass += 1;
        let mut names = Vec::new();
        if let Some(name) = identity.profile_name() {
            names.extend(name_patterns(name, identity.ansi_name.as_deref(), width));
        }
        if let Some(short) = identity.short_name.as_deref() {
            names.extend(name_patterns(short, None, width));
        }
        // Longest first, so a name that starts like a shorter one is masked whole.
        names.sort_by_key(|n| std::cmp::Reverse(n.len()));
        masked += mask_profile_paths(
            &mut units,
            &names,
            identity.home_folder(),
            &mut Ticker::new(&mut *progress, pass, len),
        );
        pass += 1;
    }
    progress(1.0);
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
        let mut bytes = br#"{"dir":"D:\\Users\\Name\\AppData"}"#.to_vec();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 1);
        assert_eq!(&bytes, br#"{"dir":"D:\\Users\\xxxx\\AppData"}"#);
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
    fn a_long_pc_name_is_masked_as_a_word_in_both_widths() {
        let ident = Identity {
            computer_name: Some("DESKTOP-A1B2C3D".to_string()),
            ..identity()
        };
        let mut narrow = b"host desktop-a1b2c3d up; DESKTOP-A1B2C3DX kept".to_vec();
        assert_eq!(mask_bytes(&mut narrow, &ident), 1);
        assert_eq!(&narrow, b"host xxxxxxxxxxxxxxx up; DESKTOP-A1B2C3DX kept");
        let mut utf16 = wide(r"\\DESKTOP-A1B2C3D\share");
        assert_eq!(mask_bytes(&mut utf16, &ident), 1);
        assert_eq!(utf16, wide(r"\\xxxxxxxxxxxxxxx\share"));
    }

    #[test]
    fn a_short_or_everyday_pc_name_leaves_module_names_alone() {
        let text = "GameUI.dll steamclient.dll PC load game steam";
        for pc in ["PC", "GAME", "STEAM"] {
            let ident = Identity {
                computer_name: Some(pc.to_string()),
                ..identity()
            };
            let mut narrow = text.as_bytes().to_vec();
            assert_eq!(mask_bytes(&mut narrow, &ident), 0, "{pc}");
            assert_eq!(narrow, text.as_bytes());
            let mut utf16 = wide(text);
            assert_eq!(mask_bytes(&mut utf16, &ident), 0, "{pc}");
        }
    }

    #[test]
    fn a_short_pc_name_is_still_masked_in_its_variables() {
        let ident = Identity {
            computer_name: Some("PC".to_string()),
            ..identity()
        };
        let mut bytes = b"COMPUTERNAME=PC\0USERDOMAIN=PC\0GameUI.dll".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &ident), 2);
        assert_eq!(&bytes, b"COMPUTERNAME=xx\0USERDOMAIN=xx\0GameUI.dll");
    }

    #[test]
    fn domain_and_remote_desktop_variables_are_masked() {
        let mut bytes = b"USERDNSDOMAIN=CORP.EXAMPLE\0CLIENTNAME=HOME-LAPTOP\0".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &Identity::default()), 2);
        assert_eq!(
            &bytes,
            b"USERDNSDOMAIN=xxxxxxxxxxxx\0CLIENTNAME=xxxxxxxxxxx\0"
        );
    }

    #[test]
    fn the_short_name_is_masked() {
        let ident = Identity {
            short_name: Some("NAMESO~1".to_string()),
            ..Identity::from_profile(r"D:\Users\Name Someone")
        };
        let mut bytes = wide(r"D:\Users\NAMESO~1\AppData\Local\Temp");
        assert_eq!(mask_bytes(&mut bytes, &ident), 1);
        assert_eq!(bytes, wide(r"D:\Users\xxxxxxxx\AppData\Local\Temp"));
    }

    #[test]
    fn a_non_ascii_name_is_masked_in_its_ansi_form_and_in_utf16_any_case() {
        let ident = Identity {
            ansi_name: Some(b"Jos\xE9".to_vec()),
            ..Identity::from_profile(r"D:\Users\José")
        };
        let mut ansi = b"D:\\Users\\Jos\xE9\\x".to_vec();
        assert_eq!(mask_bytes(&mut ansi, &ident), 1);
        assert_eq!(&ansi, b"D:\\Users\\xxxx\\x");
        let mut upper = wide(r"D:\USERS\JOSÉ\x");
        assert_eq!(mask_bytes(&mut upper, &ident), 1);
        assert_eq!(upper, wide(r"D:\USERS\xxxx\x"));
    }

    #[test]
    fn the_name_as_a_bare_word_is_kept() {
        let mut bytes = b"spray name_teamwork.png".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 0);
        assert_eq!(&bytes, b"spray name_teamwork.png");
    }

    #[test]
    fn masking_reports_its_progress_up_to_the_end() {
        // 3 MiB: each pass reports a few times on the way, not only at its end.
        let mut bytes = vec![b'.'; 3 * PROGRESS_STEP_BYTES];
        let mut seen = Vec::new();
        mask_bytes_with_progress(&mut bytes, &identity(), &mut |share| seen.push(share));
        assert!(seen.len() > 2 * MASK_PASSES, "{}", seen.len());
        assert!(seen.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(seen.last().copied(), Some(1.0));
    }

    #[test]
    fn a_profile_outside_users_is_masked_after_its_own_folder_in_both_widths() {
        let ident = Identity::from_profile(r"E:\Profiles\Jane");
        let text = r"E:\Profiles\Jane\x /profiles/JANE/y ..\Profiles\jane\z";
        let want = r"E:\Profiles\xxxx\x /profiles/xxxx/y ..\Profiles\xxxx\z";
        let mut narrow = text.as_bytes().to_vec();
        assert_eq!(mask_bytes(&mut narrow, &ident), 3);
        assert_eq!(narrow, want.as_bytes());
        let mut utf16 = wide(text);
        assert_eq!(mask_bytes(&mut utf16, &ident), 3);
        assert_eq!(utf16, wide(want));
    }

    #[test]
    fn a_url_encoded_or_flattened_path_is_masked_in_both_widths() {
        let text = "f=C%3A%5CUsers%5CName%5Cx g=%2fusers%2F%2fname h=c--Users-Name-Repos";
        let want = "f=C%3A%5CUsers%5Cxxxx%5Cx g=%2fusers%2F%2fxxxx h=c--Users-xxxx-Repos";
        let mut narrow = text.as_bytes().to_vec();
        assert_eq!(mask_bytes(&mut narrow, &identity()), 3);
        assert_eq!(narrow, want.as_bytes());
        let mut utf16 = wide(text);
        assert_eq!(mask_bytes(&mut utf16, &identity()), 3);
        assert_eq!(utf16, wide(want));
    }

    #[test]
    fn a_users_word_that_is_not_a_flattened_path_is_kept() {
        let text = b"users-Name and c---Users--Name and Users-Name";
        let mut bytes = text.to_vec();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 0);
        assert_eq!(&bytes, text);
    }

    #[test]
    fn a_short_pc_name_is_masked_as_a_shares_host_only() {
        let ident = Identity {
            computer_name: Some("BOX7".to_string()),
            ..identity()
        };
        let text = r"\\BOX7\share //box7/c$ BOX7 xBOX7 \\BOX7X\s";
        let want = r"\\xxxx\share //xxxx/c$ BOX7 xBOX7 \\BOX7X\s";
        let mut narrow = text.as_bytes().to_vec();
        assert_eq!(mask_bytes(&mut narrow, &ident), 2);
        assert_eq!(narrow, want.as_bytes());
        let mut utf16 = wide(text);
        assert_eq!(mask_bytes(&mut utf16, &ident), 2);
        assert_eq!(utf16, wide(want));
    }

    #[test]
    fn the_steam_sign_in_is_masked_as_a_word_outside_its_variables() {
        let ident = Identity {
            steam_login: Some("fraglord77".to_string()),
            ..identity()
        };
        let text = b"Logged in as FRAGLORD77; config/fraglord77.vdf; fraglord77x kept";
        let mut bytes = text.to_vec();
        assert_eq!(mask_bytes(&mut bytes, &ident), 2);
        assert_eq!(
            &bytes,
            b"Logged in as xxxxxxxxxx; config/xxxxxxxxxx.vdf; fraglord77x kept"
        );
        let mut utf16 = wide("user fraglord77\0");
        assert_eq!(mask_bytes(&mut utf16, &ident), 1);
        assert_eq!(utf16, wide("user xxxxxxxxxx\0"));
    }

    #[test]
    fn a_short_steam_sign_in_is_masked_only_in_its_variables() {
        let ident = Identity {
            steam_login: Some("bob".to_string()),
            ..identity()
        };
        let mut bytes = b"SteamUser=bob\0bob \\\\bob\\x".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &ident), 1);
        assert_eq!(&bytes, b"SteamUser=xxx\0bob \\\\bob\\x");
    }

    #[test]
    fn a_dump_without_the_profile_is_untouched() {
        let mut bytes = b"D:\\Users\\Public\\x".to_vec();
        assert_eq!(mask_bytes(&mut bytes, &identity()), 0);
        assert_eq!(&bytes, b"D:\\Users\\Public\\x");
    }
}
