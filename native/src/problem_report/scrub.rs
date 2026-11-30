//! Takes the Windows user name out of what a problem report attaches (#934).
//!
//! The logs print paths, and a path under the user's profile names their
//! Windows account (`C:\Users\<name>\...`). Every text file in a report has
//! the profile folder replaced with `%USERPROFILE%`; a crash dump is binary,
//! where a longer replacement would shift every offset after it, so the user
//! name in its paths is masked with as many `x`s instead.
//!
//! Player names and SteamIDs stay: they are public in every demo, and a log
//! that can't be matched to a demo is no help (#934's decisions).

/// What a profile folder is replaced with in a text file.
pub const PROFILE_PLACEHOLDER: &str = "%USERPROFILE%";

/// The profile folder split into its parts (`C:`, `Users`, `<name>`), or
/// `None` when it is too short to replace safely: a bare drive would turn
/// every path on it into the placeholder.
fn profile_parts(profile: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = profile
        .split(['\\', '/'])
        .filter(|p| !p.is_empty())
        .collect();
    (parts.len() >= 2).then_some(parts)
}

fn is_separator(c: char) -> bool {
    c == '\\' || c == '/'
}

fn same_letter(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

/// Whether the folder name ends before `rest`: `D:\Users\name` must not
/// match the start of `D:\Users\names` or `D:\Users\name.old`, but does
/// match before a separator, a quote, a space, the end, or a full stop that
/// ends a sentence.
fn ends_a_name(rest: &str) -> bool {
    let mut chars = rest.chars();
    match chars.next() {
        None => true,
        Some(c) if is_separator(c) => true,
        Some('.') => !chars.next().is_some_and(char::is_alphanumeric),
        Some(c) => !(c.is_alphanumeric() || c == '_' || c == '-' || c == '$' || c == '~'),
    }
}

/// The byte length of `parts` matched at the start of `text`, any case, with
/// a run of one or more `\` or `/` between parts (a `{:?}` path doubles its
/// backslashes, a JSON one too), or `None`.
fn match_profile(text: &str, parts: &[&str]) -> Option<usize> {
    let mut pos = 0;
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            let seps = text[pos..]
                .char_indices()
                .find(|&(_, c)| !is_separator(c))
                .map_or(text.len() - pos, |(at, _)| at);
            if seps == 0 {
                return None;
            }
            pos += seps;
        }
        let mut chars = text[pos..].char_indices();
        for want in part.chars() {
            let (_, got) = chars.next()?;
            if !same_letter(got, want) {
                return None;
            }
        }
        pos += chars.next().map_or(text.len() - pos, |(at, _)| at);
    }
    ends_a_name(&text[pos..]).then_some(pos)
}

/// `text` with every path to the `profile` folder (`C:\Users\<name>\...`) replaced
/// by [`PROFILE_PLACEHOLDER`], in any case and with either slash. Text with no
/// such path comes back unchanged.
pub fn scrub_text(text: &str, profile: &str) -> String {
    let Some(parts) = profile_parts(profile) else {
        return text.to_string();
    };
    let first = parts[0];
    let mut out = String::with_capacity(text.len());
    let mut copied_to = 0;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let starts_here = rest
            .chars()
            .next()
            .zip(first.chars().next())
            .is_some_and(|(c, f)| same_letter(c, f));
        if starts_here && let Some(len) = match_profile(rest, &parts) {
            out.push_str(&text[copied_to..at]);
            out.push_str(PROFILE_PLACEHOLDER);
            at += len;
            copied_to = at;
            continue;
        }
        at += rest.chars().next().map_or(1, char::len_utf8);
    }
    out.push_str(&text[copied_to..]);
    out
}

/// What a masked user-name byte becomes in a crash dump.
const MASK: u8 = b'x';

/// One code unit of a pattern: a path separator matches either slash, a
/// letter matches in either ASCII case.
#[derive(Clone, Copy)]
enum Unit {
    Separator,
    Exact(u16),
}

fn unit_matches(want: Unit, got: u16) -> bool {
    match want {
        Unit::Separator => got == u16::from(b'\\') || got == u16::from(b'/'),
        Unit::Exact(w) => {
            let lower = |u: u16| {
                if (u16::from(b'A')..=u16::from(b'Z')).contains(&u) {
                    u + 32
                } else {
                    u
                }
            };
            lower(w) == lower(got)
        }
    }
}

/// `lead` then `name` as code units, and where the name starts in them. A
/// `\` or `/` in `lead` matches either slash.
fn pattern_units(lead: &str, name: &str, encode: &dyn Fn(&str) -> Vec<u16>) -> (Vec<Unit>, usize) {
    let mut units = Vec::new();
    let mut buf = [0u8; 4];
    for c in lead.chars() {
        if is_separator(c) {
            units.push(Unit::Separator);
        } else {
            units.extend(encode(c.encode_utf8(&mut buf)).into_iter().map(Unit::Exact));
        }
    }
    let name_start = units.len();
    units.extend(encode(name).into_iter().map(Unit::Exact));
    (units, name_start)
}

/// What comes before the user name where a dump holds it: the profile path
/// without its drive (`\Users\`, which also covers `HOMEPATH`), or the whole
/// path before the name when it is that short, and the environment block's
/// `USERNAME=`.
fn dump_leads(parts: &[&str]) -> Vec<String> {
    let before_name = &parts[..parts.len() - 1];
    let path_lead = if before_name.len() >= 2 {
        format!("\\{}\\", before_name[1..].join("\\"))
    } else {
        format!("{}\\", before_name.join("\\"))
    };
    vec![path_lead, "USERNAME=".to_string()]
}

/// Masks the user name wherever `units` occur in `haystack`, read as code
/// units `width` bytes wide (1 for UTF-8, 2 for UTF-16LE). Returns how many
/// paths were masked.
fn mask_units(haystack: &mut [u8], units: &[Unit], name_start: usize, width: usize) -> usize {
    let read = |bytes: &[u8], i: usize| -> u16 {
        if width == 1 {
            u16::from(bytes[i])
        } else {
            u16::from_le_bytes([bytes[i], bytes[i + 1]])
        }
    };
    let span = units.len() * width;
    if span == 0 || haystack.len() < span {
        return 0;
    }
    let mut masked = 0;
    let mut i = 0;
    while i + span <= haystack.len() {
        let hit = units
            .iter()
            .enumerate()
            .all(|(k, &u)| unit_matches(u, read(haystack, i + k * width)));
        if !hit {
            // One byte on, not one unit: a UTF-16 string in a dump need not
            // start at an even offset.
            i += 1;
            continue;
        }
        for k in name_start..units.len() {
            let at = i + k * width;
            haystack[at] = MASK;
            if width == 2 {
                haystack[at + 1] = 0;
            }
        }
        masked += 1;
        i += span;
    }
    masked
}

/// Masks the user name in every path to `profile` inside a binary file (a
/// crash dump), with or without its drive (`HOMEPATH` has none), and in the
/// environment block's `USERNAME=`, in both the 8-bit and the UTF-16 forms
/// Windows stores text in, keeping the file's length so nothing after it
/// moves. Returns how many were masked.
pub fn mask_bytes(bytes: &mut [u8], profile: &str) -> usize {
    let Some(parts) = profile_parts(profile) else {
        return 0;
    };
    let Some(name) = parts.last() else {
        return 0;
    };
    let narrow = |s: &str| s.bytes().map(u16::from).collect::<Vec<_>>();
    let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    let mut masked = 0;
    for lead in dump_leads(&parts) {
        let (units, at) = pattern_units(&lead, name, &narrow);
        masked += mask_units(bytes, &units, at, 1);
        let (units, at) = pattern_units(&lead, name, &wide);
        masked += mask_units(bytes, &units, at, 2);
    }
    masked
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROFILE: &str = r"D:\Users\Name";

    #[test]
    fn a_backslash_path_becomes_the_placeholder() {
        assert_eq!(
            scrub_text(r"saved D:\Users\Name\Videos\a.mp4", PROFILE),
            r"saved %USERPROFILE%\Videos\a.mp4"
        );
    }

    #[test]
    fn a_forward_slash_path_in_another_case_is_replaced_too() {
        assert_eq!(
            scrub_text("opened d:/users/NAME/Desktop/x.dem", PROFILE),
            "opened %USERPROFILE%/Desktop/x.dem"
        );
    }

    #[test]
    fn a_debug_printed_path_with_doubled_backslashes_is_replaced() {
        assert_eq!(
            scrub_text(r#"path: "D:\\Users\\Name\\AppData""#, PROFILE),
            r#"path: "%USERPROFILE%\\AppData""#
        );
    }

    #[test]
    fn a_longer_name_that_starts_the_same_is_left_alone() {
        let text = r"D:\Users\Names\a and D:\Users\Name.old\b";
        assert_eq!(scrub_text(text, PROFILE), text);
    }

    #[test]
    fn the_profile_itself_at_the_end_of_a_sentence_is_replaced() {
        assert_eq!(
            scrub_text(r"Home is D:\Users\Name.", PROFILE),
            "Home is %USERPROFILE%."
        );
    }

    #[test]
    fn every_occurrence_on_a_line_is_replaced() {
        assert_eq!(
            scrub_text(r"D:\Users\Name\a -> D:/Users/name/b", PROFILE),
            r"%USERPROFILE%\a -> %USERPROFILE%/b"
        );
    }

    #[test]
    fn text_around_non_ascii_letters_survives() {
        assert_eq!(
            scrub_text(r"Spieler Jürgen in D:\Users\Name\dod — ok", PROFILE),
            r"Spieler Jürgen in %USERPROFILE%\dod — ok"
        );
    }

    #[test]
    fn a_non_ascii_user_name_matches_in_any_case() {
        assert_eq!(
            scrub_text(r"D:\USERS\JOSÉ\x", r"D:\Users\josé"),
            r"%USERPROFILE%\x"
        );
    }

    #[test]
    fn a_profile_that_is_only_a_drive_replaces_nothing() {
        assert_eq!(scrub_text(r"C:\Games\x", r"C:\"), r"C:\Games\x");
        assert_eq!(scrub_text(r"C:\Games\x", ""), r"C:\Games\x");
    }

    #[test]
    fn player_names_and_steam_ids_are_kept() {
        let line = "m00cat (STEAM_0:1:6155141) killed Name";
        assert_eq!(scrub_text(line, PROFILE), line);
    }

    #[test]
    fn a_dump_keeps_its_length_and_loses_the_name_in_narrow_paths() {
        let mut bytes = b"\x00\x01D:\\Users\\name\\AppData\x00tail".to_vec();
        let before = bytes.len();
        assert_eq!(mask_bytes(&mut bytes, PROFILE), 1);
        assert_eq!(bytes.len(), before);
        assert_eq!(&bytes, b"\x00\x01D:\\Users\\xxxx\\AppData\x00tail");
    }

    #[test]
    fn a_dump_loses_the_name_in_utf16_paths() {
        let wide = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let mut bytes = vec![0xAB];
        bytes.extend(wide("d:/users/NAME/x"));
        assert_eq!(mask_bytes(&mut bytes, PROFILE), 1);
        let mut expected = vec![0xAB];
        expected.extend(wide("d:/users/xxxx/x"));
        assert_eq!(bytes, expected);
    }

    #[test]
    fn a_dump_loses_the_name_in_homepath_and_username() {
        let wide = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let mut bytes = wide("HOMEDRIVE=D:\0HOMEPATH=\\Users\\Name\0USERNAME=name\0");
        assert_eq!(mask_bytes(&mut bytes, PROFILE), 2);
        assert_eq!(
            bytes,
            wide("HOMEDRIVE=D:\0HOMEPATH=\\Users\\xxxx\0USERNAME=xxxx\0")
        );
    }

    #[test]
    fn a_dump_without_the_profile_is_untouched() {
        let mut bytes = b"D:\\Users\\Public\\x".to_vec();
        assert_eq!(mask_bytes(&mut bytes, PROFILE), 0);
        assert_eq!(&bytes, b"D:\\Users\\Public\\x");
    }
}
