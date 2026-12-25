//! Cuts every path in a log that Studio sends down to its last name
//! (`D:\Videos\Match 1\a.mp4` becomes `a.mp4`), so a sent report doesn't
//! show how the user's folders are named or arranged (#2147).
//!
//! Only a sent log is cut. A saved one keeps its folder paths, since the
//! user sends that file themselves (#934's decisions). It runs after
//! [`super::scrub`] and [`super::mask`], which find a name by the path
//! around it.
//!
//! A log writes paths without quotes and folder names have spaces, so where
//! a path ends is a guess. When in doubt the cut takes more: words between
//! two paths can go with them, a folder name should not stay. A path that
//! names a folder keeps that folder's own name (`D:\Videos\Match 1` becomes
//! `Match 1`). What stays as it is: a web address, and a relative path that
//! names no file (`dod/maps`), which can't be told from "kills/deaths".

use super::scrub::{OTHER_USER_PLACEHOLDER, separator_len, separators_len};

/// The kinds of file the logs name. One of these with something other than a
/// letter or digit after it ends a path (`a.dem was opened`), and makes a
/// relative path one (`dod/maps/dod_anzio.bsp`).
const FILE_EXTENSIONS: [&str; 45] = [
    "avi",
    "bak",
    "bat",
    "blend",
    "bmp",
    "bsp",
    "cfg",
    "com",
    "csv",
    "dat",
    "dem",
    "dll",
    "dmp",
    "dodstudio",
    "edl",
    "exe",
    "gz",
    "ini",
    "jpg",
    "js",
    "json",
    "log",
    "lst",
    "md",
    "mdl",
    "mkv",
    "mov",
    "mp3",
    "mp4",
    "part",
    "png",
    "py",
    "rar",
    "res",
    "spr",
    "tga",
    "tmp",
    "txt",
    "veg",
    "vdf",
    "wad",
    "wav",
    "webp",
    "xml",
    "zip",
];

/// `text` with every path cut to its last name (see the module's comment).
/// Never reads a path across a line break.
pub fn cut_folder_paths(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        cut_line(line, &mut out);
    }
    out
}

fn cut_line(line: &str, out: &mut String) {
    let mut at = 0;
    let mut before = None;
    while let Some(c) = line[at..].chars().next() {
        let rest = &line[at..];
        if starts_a_word(before) {
            if let Some(len) = web_address_len(rest) {
                out.push_str(&rest[..len]);
                at += len;
                before = rest[..len].chars().next_back();
                continue;
            }
            if let Some(name_at) = path_name_at(rest, before) {
                at += name_at;
                // The kept name is not the start of another path.
                before = Some('_');
                continue;
            }
        }
        out.push(c);
        before = Some(c);
        at += c.len_utf8();
    }
}

/// Whether a path can start after `before`. A letter outside ASCII counts as
/// the end of a word: a language written without spaces can have a path right
/// after its text.
fn starts_a_word(before: Option<char>) -> bool {
    before.is_none_or(|c| {
        !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '%' | '\\' | '/'))
    })
}

/// The byte length of the web address `rest` starts with, up to a blank or a
/// quote; `None` when it doesn't start with one. A `file:` address is a path.
fn web_address_len(rest: &str) -> Option<usize> {
    let scheme_len = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric())
        .count();
    let scheme = &rest[..scheme_len];
    if scheme_len < 2 || scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    rest[scheme_len..].starts_with("://").then(|| {
        rest.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>'))
            .unwrap_or(rest.len())
    })
}

/// How a path starts, which decides how sure we are that it is one.
struct Lead {
    /// The bytes before its first folder's name.
    len: usize,
    /// It must also name a file to count as a path.
    needs_file: bool,
    /// Its folders' names may hold spaces.
    spaces: bool,
}

/// Where the last name of the path at the start of `rest` begins, or `None`
/// when no path with a folder in it starts there. `before` is the character
/// before it, whose closing partner ends the path.
fn path_name_at(rest: &str, before: Option<char>) -> Option<usize> {
    let lead = rooted_lead(rest).or_else(|| relative_lead(rest))?;
    let walked = walk(rest, &lead, before)?;
    let cuts_a_folder = walked.name_at > 0;
    (cuts_a_folder && (walked.names_a_file || !lead.needs_file)).then_some(walked.name_at)
}

/// The lead of a path that starts at a root: a drive, a network PC, `\\?\`,
/// `file:///`, `%USERPROFILE%`, `~`, `..`, or a single `/`.
fn rooted_lead(rest: &str) -> Option<Lead> {
    let sure = |len| {
        Some(Lead {
            len,
            needs_file: false,
            spaces: true,
        })
    };
    let file_len = if rest
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
    {
        5
    } else {
        0
    };
    let seps = separators_len(&rest[file_len..]);
    let after = &rest[file_len + seps..];
    let device = device_prefix_len(after);
    let drive = drive_len(&after[device..]);
    let start = file_len + seps + device + drive;
    if drive > 0 || (seps > 0 && (file_len > 0 || device > 0)) {
        return sure(start);
    }
    if let Some(len) = variable_or_dots_len(rest) {
        return sure(len);
    }
    // A share (`\\PC\demos`) or a path from the root (`/mnt/c/`,
    // `\Users\`): its first folder is right before a separator, or this is
    // a comment (`// note`) or a command (`/help`).
    let first = after.find(|c: char| c.is_whitespace() || ends_any_path(c));
    let first = &after[..first.unwrap_or(after.len())];
    let has_folder =
        (1..first.len()).any(|at| first.is_char_boundary(at) && separator_len(&first[at..]) > 0);
    if seps == 0 || !has_folder {
        return None;
    }
    let one_backslash = seps == 1 && rest.starts_with('\\');
    Some(Lead {
        len: seps,
        needs_file: one_backslash,
        spaces: true,
    })
}

/// The byte length of `?\` or `.\` at the start of `rest`, what a `\\?\` or
/// `\\.\` path has after its first separators, or 0.
fn device_prefix_len(rest: &str) -> usize {
    if !rest.starts_with(['?', '.']) || rest.starts_with("..") {
        return 0;
    }
    match separators_len(&rest[1..]) {
        0 => 0,
        seps => 1 + seps,
    }
}

/// The byte length of a drive and the separators after it at the start of
/// `rest` (`D:\`, `D:\\`, `D%3A%5C`), or 0.
fn drive_len(rest: &str) -> usize {
    if !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return 0;
    }
    let after = &rest[1..];
    let colon = if after.starts_with(':') {
        1
    } else if after
        .get(..3)
        .is_some_and(|t| t.eq_ignore_ascii_case("%3a"))
    {
        3
    } else {
        return 0;
    };
    match separators_len(&after[colon..]) {
        0 => 0,
        seps => 1 + colon + seps,
    }
}

/// The byte length of `%NAME%`, `~` or `..` and the separators after it at
/// the start of `rest`, or `None`.
fn variable_or_dots_len(rest: &str) -> Option<usize> {
    let word = if let Some(after) = rest.strip_prefix('%') {
        let name = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'(' | b')'))
            .count();
        (name > 0 && after[name..].starts_with('%')).then_some(name + 2)?
    } else if rest.starts_with("..") {
        2
    } else if rest.starts_with(['~', '.']) {
        1
    } else {
        return None;
    };
    match separators_len(&rest[word..]) {
        0 => None,
        seps => Some(word + seps),
    }
}

/// The lead of a path that starts with a folder's name. Its first word must
/// have a separator in it. Written with `\`, or with `..` in it, its folders
/// may have spaces in their names; with `/` it ends at the first blank, since
/// a sentence can hold a `/`.
fn relative_lead(rest: &str) -> Option<Lead> {
    let word_end = rest
        .find(|c: char| c.is_whitespace() || ends_any_path(c))
        .unwrap_or(rest.len());
    let word = &rest[..word_end];
    let first = word
        .char_indices()
        .map(|(at, _)| at)
        .find(|&at| separator_len(&word[at..]) > 0)?;
    if first == 0 {
        return None;
    }
    let climbs = word.contains("../") || word.contains("..\\");
    Some(Lead {
        len: 0,
        needs_file: !climbs,
        spaces: climbs || word[first..].starts_with('\\'),
    })
}

/// Whether `c` ends a path wherever it stands: Windows allows none of these
/// in a name.
fn ends_any_path(c: char) -> bool {
    c.is_control() || matches!(c, '"' | '|' | '*' | '?' | '<' | '>' | ':' | '→')
}

/// What closes the quote or bracket a path was written in.
fn closing_partner(before: Option<char>) -> Option<char> {
    match before? {
        '\'' => Some('\''),
        '`' => Some('`'),
        '“' => Some('”'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

/// One folder's or file's name in a path.
struct Name<'a> {
    text: &'a str,
    /// The separators after it, 0 when the path ends with it.
    separators: usize,
}

/// The name at `at` in `rest`: up to a separator or to what ends the path.
fn name_at<'a>(rest: &'a str, at: usize, lead: &Lead, closer: Option<char>) -> Name<'a> {
    let text = &rest[at..];
    let mut depth = 0u32;
    let mut skip_to = 0;
    for (i, c) in text.char_indices() {
        if i < skip_to {
            continue;
        }
        let separators = separators_len(&text[i..]);
        if separators > 0 {
            return Name {
                text: &text[..i],
                separators,
            };
        }
        if text[i..].starts_with(OTHER_USER_PLACEHOLDER) {
            skip_to = i + OTHER_USER_PLACEHOLDER.len();
            continue;
        }
        let after = &text[i + c.len_utf8()..];
        let mut closes = Some(c) == closer;
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => closes = true,
            ')' => depth -= 1,
            _ => {}
        }
        // A closing mark right before a separator is part of the name.
        let ends = ends_any_path(c)
            || (closes && separator_len(after) == 0 && !after.starts_with(char::is_alphanumeric))
            || (!lead.spaces && c.is_whitespace());
        if ends {
            return Name {
                text: &text[..i],
                separators: 0,
            };
        }
    }
    Name {
        text,
        separators: 0,
    }
}

/// What a name says about where its path ends.
#[derive(PartialEq, Eq)]
enum FileName {
    /// It holds no file's name.
    No,
    /// It ends with a file's name.
    Whole,
    /// It starts with a file's name and goes on with other text.
    ThenText,
}

/// Whether `name` is, or starts with, a file's name of a kind in
/// [`FILE_EXTENSIONS`].
fn file_name(name: &str) -> FileName {
    for (dot, _) in name.match_indices('.') {
        let after = &name[dot + 1..];
        let len = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric())
            .count();
        let known = FILE_EXTENSIONS
            .iter()
            .any(|e| e.eq_ignore_ascii_case(&after[..len]));
        if !known {
            continue;
        }
        let tail = &after[len..];
        // `.` alone can end a sentence; `a.json.part` goes on.
        if tail.is_empty() || tail == "." {
            return FileName::Whole;
        }
        let goes_on = tail
            .strip_prefix('.')
            .is_some_and(|t| t.starts_with(char::is_alphanumeric));
        if !goes_on && !tail.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '-')) {
            return FileName::ThenText;
        }
    }
    FileName::No
}

/// Whether the text of a name says that its path ended inside it and what
/// follows is something else: another path (`b to ..\`, `b to %TEMP%\`,
/// `b to \\PC\`) or a count (`b (3/40)`).
fn ends_before_its_separator(name: &str, after: &str) -> bool {
    let Some(blank) = name.rfind(char::is_whitespace) else {
        return false;
    };
    let word = name[blank..].trim_start();
    if word.is_empty() || word == ".." || word == "~" {
        return true;
    }
    if word.len() > 2 && word.starts_with('%') && word.ends_with('%') {
        return true;
    }
    let count = word.trim_start_matches(['(', '[']);
    let is_number = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let next = after
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(after.len());
    is_number(count)
        && next > 0
        && !after[next..].starts_with(|c: char| c.is_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// A path's last name.
struct Walked {
    name_at: usize,
    names_a_file: bool,
}

/// Walks the names of the path that starts with `lead` and returns its last
/// one, or `None` when it has none (a bare `D:\`).
fn walk(rest: &str, lead: &Lead, before: Option<char>) -> Option<Walked> {
    let closer = closing_partner(before);
    let mut at = lead.len;
    let mut last: Option<Walked> = None;
    loop {
        let name = name_at(rest, at, lead, closer);
        // A path that ended with a separator (`D:\demos\ and more`).
        if name.text.is_empty() || name.text.starts_with(char::is_whitespace) {
            return last;
        }
        let file = file_name(name.text);
        let here = Walked {
            name_at: at,
            names_a_file: file != FileName::No,
        };
        let next = at + name.text.len() + name.separators;
        if name.separators == 0
            || file == FileName::ThenText
            || ends_before_its_separator(name.text, &rest[next..])
        {
            return Some(here);
        }
        last = Some(here);
        at = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(cases: &[(&str, &str)]) {
        for (text, want) in cases {
            assert_eq!(cut_folder_paths(text), *want, "from {text:?}");
        }
    }

    #[test]
    fn a_path_keeps_only_its_files_own_name() {
        check(&[
            (r"Opened D:\demos\ktp\match.dem", "Opened match.dem"),
            (
                r"Saved %USERPROFILE%\Videos\a.mp4 (3.0 MB)",
                "Saved a.mp4 (3.0 MB)",
            ),
            (r"from \\xxxxxxxxxx\demos\match.dem.", "from match.dem."),
            (r"\\?\D:\demos\match.dem", "match.dem"),
            ("D:/demos/match.dem: 3 kills", "match.dem: 3 kills"),
            (
                r#"path: "D:\\Jane's demos\\a.dem", 2"#,
                r#"path: "a.dem", 2"#,
            ),
            ("file:///D:/demos/a.dem", "a.dem"),
            ("D%3A%5Cdemos%5Ca.dem", "a.dem"),
            ("/mnt/d/demos/a.dem", "a.dem"),
        ]);
    }

    #[test]
    fn a_folder_with_spaces_goes_with_or_without_quotes() {
        check(&[
            (
                r"Copied D:\Jane Doe\Our wedding (2025)\clip one.mp4 in 2 s",
                "Copied clip one.mp4 in 2 s",
            ),
            (
                r#"Copied "D:\Jane Doe\Our wedding\clip one.mp4" in 2 s"#,
                r#"Copied "clip one.mp4" in 2 s"#,
            ),
            (
                r"'D:\Jane's clips\a.mp4' and `D:\b c\d.mp4`",
                "'a.mp4' and `d.mp4`",
            ),
            (
                r"(from D:\Program Files (x86)\Steam\hl.exe) done",
                "(from hl.exe) done",
            ),
            (r"D:\My clips/Jane wedding/a.mp4", "a.mp4"),
        ]);
    }

    #[test]
    fn a_folder_path_keeps_the_folders_own_name() {
        check(&[
            (r"Scanning D:\Videos\Match 1", "Scanning Match 1"),
            (r"Scanning D:\Videos\Match 1\", r"Scanning Match 1\"),
            (r"D:\Users\<user>\clips is gone", "clips is gone"),
            (r"D:\Users\<user>", "<user>"),
        ]);
    }

    #[test]
    fn two_paths_on_a_line_are_both_cut() {
        check(&[
            (
                r"Moved D:\a b\c.dem to E:\d e\f.dem",
                "Moved c.dem to f.dem",
            ),
            (r"Moved D:\a b\c to E:\d e\f", "Moved c to f"),
            (r"Moved D:\a\c to %USERPROFILE%\d\f", "Moved c to f"),
            (r"Moved D:\a\c to \\PC\d\f", "Moved c to f"),
            (r"Moved D:\a\c to ../../d/f.dem", "Moved c to f.dem"),
            (r"D:\a\b.dem -> D:\c\d.dem", "b.dem -> d.dem"),
            (
                r"D:\a\b.dem and dod\maps\dod_anzio.bsp",
                "b.dem and dod_anzio.bsp",
            ),
        ]);
    }

    #[test]
    fn studios_climbing_demo_path_is_cut() {
        check(&[
            (
                r#"sent "viewdemo "../../../%USERPROFILE%/Jane demos/scrim.dem"" to the game"#,
                r#"sent "viewdemo "scrim.dem"" to the game"#,
            ),
            (
                r"asked for C:\Steam\Half-Life\dod\../../../Users/x y/a.dem",
                "asked for a.dem",
            ),
            (r"dod\../../../x y/a.dem", "a.dem"),
        ]);
    }

    #[test]
    fn a_relative_path_is_cut_when_it_names_a_file() {
        check(&[
            (
                "loaded dod/maps/dod_anzio.bsp now",
                "loaded dod_anzio.bsp now",
            ),
            (r"loaded Videos\Jane clips\a.mp4", "loaded a.mp4"),
            (
                "wrote logs/activity_20261130.md",
                "wrote activity_20261130.md",
            ),
        ]);
    }

    #[test]
    fn text_that_is_no_path_stays() {
        for text in [
            "12/40 demos, kills/deaths and/or 3 MB/s",
            "see https://github.com/ccoventry/dod-studio/issues/934 for more",
            "[12:00:01] -|x|- m00cat (STEAM_0:1:6155141) killed Name",
            "drive D:\\ is full, D: too",
            "ran \"say /me waves\" and /help",
            "remote: Studio ran \\\"rcon_password <hidden>\\\"",
            "crash at client.dll+0x225cc",
            "// a comment",
            "",
        ] {
            assert_eq!(cut_folder_paths(text), text);
        }
    }

    #[test]
    fn a_count_after_a_folder_path_stays() {
        check(&[
            (
                r"Take D:\caps\take0001 done (3/40)",
                "Take take0001 done (3/40)",
            ),
            (r"Take D:\caps\take0001 is 3/40", "Take take0001 is 3/40"),
        ]);
    }

    #[test]
    fn a_path_ends_with_its_line() {
        assert_eq!(
            cut_folder_paths("D:\\a\\b c\nkills\\deaths\r\nD:\\d\\e\r\n"),
            "b c\nkills\\deaths\r\ne\r\n"
        );
    }

    #[test]
    fn a_path_right_after_text_without_spaces_is_cut() {
        check(&[
            (r"日D:\Jane\a.dem", "日a.dem"),
            (r"path=D:\Jane\a.dem", "path=a.dem"),
        ]);
    }
}
