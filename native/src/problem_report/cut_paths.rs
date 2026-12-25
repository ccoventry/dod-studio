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
//! `Match 1`), and a network PC named alone becomes [`NETWORK_PC`]. Inside
//! quotes the end is known, and the whole path goes, with any words after it
//! that a folder's name could hold too.
//!
//! The game names a demo from its own folder and without `.dem`
//! (`demos/jane doe/scrim`): [`GAME_DEMO_LINES`] lists where.
//!
//! What stays as it is:
//! - a web address;
//! - a relative path that names no file (`dod/maps`, which can't be told from
//!   "kills/deaths") or one of a kind not in [`FILE_EXTENSIONS`], and one on a
//!   drive with no separator after it (`D:Jane\clips`), which Studio never
//!   writes;
//! - without quotes, the first words of a relative path whose first folder has
//!   spaces in its name (`Jane Doe\clips\a.mp4` becomes `Jane a.mp4`), or any
//!   of its folders when it is written with `/`;
//! - without quotes, what follows a file's name and a comma, an open bracket
//!   or one of [`LINKING_WORDS`] (`D:\a.zip from Jane\b`), which reads as the
//!   start of another path; and what follows a program's options.

use super::scrub::{OTHER_USER_PLACEHOLDER, separator_len, separators_len};

/// The kinds of file the logs name. One of these with something other than a
/// letter or digit after it ends a path (`a.dem was opened`), and makes a
/// relative path one (`dod/maps/dod_anzio.bsp`).
pub(super) const FILE_EXTENSIONS: [&str; 45] = [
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

/// A line that names a demo as the game does.
struct DemoLine {
    /// What stands right before the name.
    start: &'static str,
    /// What ends the name.
    ends: &'static [&'static str],
    /// The line names a demo only when one of `ends` follows. Otherwise the
    /// name ends with the line at the latest.
    needs_end: bool,
}

const fn demo_line(
    start: &'static str,
    ends: &'static [&'static str],
    needs_end: bool,
) -> DemoLine {
    DemoLine {
        start,
        ends,
        needs_end,
    }
}

/// Where the game's log and Studio's name a demo as the game does: the lines
/// of `demo_locate.rs`, `fast_load.rs`, `demo_list_folders.rs`,
/// `review_ask.rs` and `demo_damage/viewdemo.rs` in goldsrc-hooks, and console
/// lines. A longer start comes before a shorter one that it holds.
const GAME_DEMO_LINES: [DemoLine; 12] = [
    demo_line("demo_locate: can't find ", &["; tried "], false),
    demo_line("demo_locate: ", &[" opens "], true),
    demo_line("fast_load: ", &[" loaded in "], true),
    demo_line("demo_list_folders: opened ", &[], false),
    demo_line("demo_list_folders: ", &[" not loaded -- "], true),
    demo_line("can't find ", &[" in the game's folders", ": "], true),
    demo_line("viewdemo \"", &["\\\"", "\""], false),
    demo_line("viewdemo \\\"", &["\\\""], false),
    demo_line("playdemo \"", &["\\\"", "\""], false),
    demo_line("playdemo \\\"", &["\\\""], false),
    demo_line("viewdemo ", &[": ", " -- ", ";", "\\\"", "\"", "`"], false),
    demo_line("playdemo ", &[": ", " -- ", ";", "\\\"", "\"", "`"], false),
];

/// What follows `viewdemo` or `playdemo` in a sentence about the command
/// (`the game's viewdemo can't play. ... saved as x/y.dem`) and not in the
/// command itself: no demo is named there.
const SENTENCE_AFTER_THE_COMMAND: &str = "can't ";

/// The words that can stand between two paths: after a file's name and one of
/// these, the next `\` belongs to another path (`a.dem and dod\maps\x.bsp`).
pub(super) const LINKING_WORDS: [&str; 16] = [
    "and", "as", "at", "by", "for", "from", "in", "into", "is", "of", "on", "or", "over", "to",
    "was", "with",
];

/// What a network PC named without a folder (`\\PC`) is replaced with.
pub const NETWORK_PC: &str = "<network PC>";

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
    // The brackets the text has opened so far, not those in a path's folders.
    let mut open_brackets = 0u32;
    while let Some(c) = line[at..].chars().next() {
        let rest = &line[at..];
        if starts_a_word(before) {
            if let Some(name_at) = game_demo_name_at(&line[..at], rest) {
                at += name_at;
                before = Some('_');
                continue;
            }
            if let Some(len) = web_address_len(rest) {
                out.push_str(&rest[..len]);
                at += len;
                before = rest[..len].chars().next_back();
                continue;
            }
            if let Some(len) = network_pc_len(rest) {
                out.push_str(NETWORK_PC);
                at += len;
                before = Some('_');
                continue;
            }
            if let Some(name_at) = path_name_at(rest, before, open_brackets > 0) {
                at += name_at;
                // The kept name is not the start of another path.
                before = Some('_');
                continue;
            }
        }
        match c {
            '(' => open_brackets += 1,
            ')' => open_brackets = open_brackets.saturating_sub(1),
            _ => {}
        }
        out.push(c);
        before = Some(c);
        at += c.len_utf8();
    }
}

/// Where the last name of the demo at the start of `rest` begins, when `text`
/// before it is one of [`GAME_DEMO_LINES`] and the demo is in a folder.
fn game_demo_name_at(text: &str, rest: &str) -> Option<usize> {
    let line = GAME_DEMO_LINES
        .iter()
        .find(|line| text.ends_with(line.start))?;
    if rest.starts_with(SENTENCE_AFTER_THE_COMMAND) {
        return None;
    }
    let line_end = rest.find(['\r', '\n']).unwrap_or(rest.len());
    let end = line
        .ends
        .iter()
        .filter_map(|end| rest[..line_end].find(end))
        .min();
    if line.needs_end && end.is_none() {
        return None;
    }
    let end = end.unwrap_or(line_end);
    let demo = rest[..end].trim_end_matches(['/', '\\']);
    demo.rfind(['/', '\\']).map(|at| at + 1)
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

/// The shortest name taken for a network PC's: a shorter one after `\\` is
/// more often an escape (`\\n`).
const MIN_PC_NAME_LEN: usize = 3;

/// The byte length of `\\PC` or `\\?\UNC\PC` (or with doubled backslashes) at
/// the start of `rest`, separators after it included, when no folder follows.
fn network_pc_len(rest: &str) -> Option<usize> {
    let backslashes = |text: &str| text.bytes().take_while(|&b| b == b'\\').count();
    let mut lead = backslashes(rest);
    if lead < 2 {
        return None;
    }
    let device = device_prefix_len(&rest[lead..]);
    if device > 0 {
        let share = &rest[lead + device..];
        if !share
            .get(..3)
            .is_some_and(|s| s.eq_ignore_ascii_case("unc"))
        {
            return None;
        }
        lead += device + 3 + backslashes(&share[3..]);
    }
    let is_in_a_name = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
    let name = &rest[lead..];
    let name = &name[..name.find(|c| !is_in_a_name(c)).unwrap_or(name.len())];
    if name.chars().count() < MIN_PC_NAME_LEN {
        return None;
    }
    let end = lead + name.len();
    // `\\PC.example.com` too, but not the full stop of a sentence.
    let domain = rest[end..]
        .split(|c| !(is_in_a_name(c) || c == '.'))
        .next()
        .map_or(0, |t| t.trim_end_matches('.').len());
    let end = end + domain;
    match separators_len(&rest[end..]) {
        // `\\PC$\demos` and `\\PC@SSL\demos` are shares.
        0 => (!first_word(&rest[end..]).contains(['\\', '/'])).then_some(end),
        seps => {
            let after = &rest[end + seps..];
            let has_folder = after.starts_with(|c: char| !c.is_whitespace() && !ends_a_name(c));
            (!has_folder).then_some(end + seps)
        }
    }
}

/// `text` up to its first blank, comma or semicolon, or to what ends any path.
fn first_word(text: &str) -> &str {
    let end = text.find(|c: char| c.is_whitespace() || matches!(c, ',' | ';') || ends_any_path(c));
    &text[..end.unwrap_or(text.len())]
}

/// Whether `c` right after a separator says that no folder follows.
fn ends_a_name(c: char) -> bool {
    ends_any_path(c) || matches!(c, ')' | ']' | '}' | ',' | ';' | '\'' | '`' | '”')
}

/// How a path starts, which decides how sure we are that it is one.
struct Lead {
    /// The bytes before its first folder's name.
    len: usize,
    /// How many names it needs to count as a path when it names no file;
    /// `None` when it must name one.
    names_without_a_file: Option<usize>,
    /// Its folders' names may hold spaces.
    spaces: bool,
}

/// A path from a lone `/` or `\` needs this many names, or a file's:
/// `/TAG/Bob` is a player.
const MIN_NAMES_FROM_A_SLASH: usize = 3;

/// Where the last name of the path at the start of `rest` begins, or `None`
/// when no path with a folder in it starts there. `before` is the character
/// before it, whose closing partner ends the path; `in_brackets` says that a
/// `(` before it is still open, so a `)` ends it too (`1) Jane` is a folder).
fn path_name_at(rest: &str, before: Option<char>, in_brackets: bool) -> Option<usize> {
    let quoted = quoted_len(rest, before)
        .map(|len| &rest[..len])
        .filter(|text| is_one_path(text));
    let whole = quoted.and_then(|text| {
        let lead = rooted_lead(text).or_else(|| quoted_relative_lead(text))?;
        Some((text, lead, End::OfText))
    });
    let (text, lead, end) = match whole {
        Some(whole) => whole,
        None => {
            let lead = rooted_lead(rest).or_else(|| relative_lead(rest))?;
            let end = End::Guessed {
                closer: closing_partner(before),
                in_brackets,
            };
            (rest, lead, end)
        }
    };
    let walked = walk(text, &lead, &end)?;
    let is_path = walked.names_a_file
        || lead
            .names_without_a_file
            .is_some_and(|needed| walked.names >= needed);
    (walked.name_at > 0 && is_path).then_some(walked.name_at)
}

/// The byte length of `rest` up to the quote that closes the one before it,
/// or `None` when `before` is no quote or none closes it on the line.
fn quoted_len(rest: &str, before: Option<char>) -> Option<usize> {
    let quote = before.filter(|c| matches!(c, '"' | '\'' | '`' | '“'))?;
    let closer = closing_partner(before).unwrap_or(quote);
    rest.char_indices()
        .find(|&(at, c)| c == closer && closes_here(&rest[at + c.len_utf8()..]))
        // The backslash of an escaped quote (`\"`) is not the path's.
        .map(|(at, _)| rest[..at].strip_suffix('\\').map_or(at, str::len))
}

/// Whether the text between two quotes is a path and nothing else: after its
/// drive it holds nothing that Windows allows in no name, and no blank stands
/// where the first folder should (`D:\ is full`).
fn is_one_path(text: &str) -> bool {
    let after_root = &text[root_len(text)..];
    !after_root.starts_with(char::is_whitespace)
        && !after_root
            .replace(OTHER_USER_PLACEHOLDER, "")
            .contains(ends_any_path)
}

/// The console commands that take a file.
const FILE_COMMANDS: [&str; 5] = ["exec", "play", "spk", "playdemo", "viewdemo"];

/// Whether quoted text is a command with a path in it and not a path alone:
/// `exec movies/hd.cfg`, or a program's options.
fn is_a_command(text: &str) -> bool {
    let mut words = text.split_whitespace();
    let has_file_command = words.clone().next().is_some_and(|first| {
        FILE_COMMANDS.contains(&first) || first.starts_with("ds_") || first.starts_with("mirv_")
    });
    has_file_command || words.any(|word| word.starts_with(['-', '+']))
}

/// Whether a closing mark with `after` behind it closes: one right before a
/// separator or a letter is part of a name (`Jane's clips`).
fn closes_here(after: &str) -> bool {
    separator_len(after) == 0 && !after.starts_with(char::is_alphanumeric)
}

/// The lead of a relative path in quotes, whose first folder may have spaces
/// in its name (`"Jane Doe\clips\a.mp4"`). Written with `/` it must end with a
/// file's name, and not start with a count (`"3/40 in a.dem"`) or be a command
/// ([`is_a_command`]).
fn quoted_relative_lead(whole: &str) -> Option<Lead> {
    let first = whole.find(['\\', '/'])?;
    let is_path = whole[first..].starts_with('\\')
        || (file_name(whole) == FileName::Whole
            && !whole[..first].ends_with(|c: char| c.is_ascii_digit())
            && !is_a_command(whole));
    (first > 0 && is_path && !whole.contains(ends_any_path)).then_some(Lead {
        len: 0,
        names_without_a_file: None,
        spaces: true,
    })
}

/// The lead of a path that starts at a root: a drive, a network PC, `\\?\`,
/// `file:///`, `%USERPROFILE%`, `~`, `..`, or a single `/`.
fn rooted_lead(rest: &str) -> Option<Lead> {
    let sure = |len| {
        Some(Lead {
            len,
            names_without_a_file: Some(1),
            spaces: true,
        })
    };
    let start = root_len(rest);
    if start > 0 {
        return sure(start);
    }
    let seps = separators_len(rest);
    let after = &rest[seps..];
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
    Some(Lead {
        len: seps,
        names_without_a_file: Some(if seps == 1 { MIN_NAMES_FROM_A_SLASH } else { 1 }),
        spaces: true,
    })
}

/// The byte length of what `rest` starts with up to a drive's first folder
/// (`D:\`, `\\?\D:\`, `file:///D:/`), or of `\\?\` or `file://` alone; 0 when
/// it starts with none of these.
fn root_len(rest: &str) -> usize {
    let is_file = rest
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:"));
    let file = if is_file { 5 } else { 0 };
    let seps = separators_len(&rest[file..]);
    let after = &rest[file + seps..];
    let device = device_prefix_len(after);
    let drive = drive_len(&after[device..]);
    if drive > 0 || (seps > 0 && (file > 0 || device > 0)) {
        file + seps + device + drive
    } else {
        0
    }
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
/// `rest` (`D:\`, `D:\\`, `D%3A%5C`, ffmpeg's `D\:/`), or 0.
fn drive_len(rest: &str) -> usize {
    if !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return 0;
    }
    let after = &rest[1..];
    let colon = if after.starts_with(':') {
        1
    } else if after.starts_with("\\:") {
        2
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
/// a sentence can hold a `/`. A quote is not its first letter: the path starts
/// after it, where [`quoted_len`] finds its end.
fn relative_lead(rest: &str) -> Option<Lead> {
    if rest.starts_with(['`', '\'', '“']) {
        return None;
    }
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
        names_without_a_file: climbs.then_some(1),
        spaces: climbs || word[first..].starts_with('\\'),
    })
}

/// Whether `c` ends a path wherever it stands: Windows allows none of these
/// in a name.
fn ends_any_path(c: char) -> bool {
    c.is_control() || matches!(c, '"' | '|' | '*' | '?' | '<' | '>' | ':' | '→')
}

/// Where a path's text ends.
enum End {
    /// With the text: it is what stands between two quotes.
    OfText,
    /// Somewhere before the end of the line, at the latest where the bracket
    /// it was written in closes, when it was.
    Guessed {
        closer: Option<char>,
        in_brackets: bool,
    },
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
fn name_at<'a>(rest: &'a str, at: usize, lead: &Lead, end: &End) -> Name<'a> {
    let text = &rest[at..];
    // Brackets opened in this name, whose closing ones don't end the path.
    let mut open_brackets = 0u32;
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
        let End::Guessed {
            closer,
            in_brackets,
        } = end
        else {
            continue;
        };
        if text[i..].starts_with(OTHER_USER_PLACEHOLDER) {
            skip_to = i + OTHER_USER_PLACEHOLDER.len();
            continue;
        }
        // `1) Jane` in a bracketed path: another `)` still closes it.
        let is_numbering = i > 0
            && text[..i].bytes().all(|b| b.is_ascii_digit())
            && text[i + c.len_utf8()..].contains(')');
        let mut closes = Some(c) == *closer || (*in_brackets && c == ')' && !is_numbering);
        if matches!(c, '(' | '[' | '{') {
            open_brackets += 1;
        } else if matches!(c, ')' | ']' | '}') && open_brackets > 0 {
            open_brackets -= 1;
            closes = false;
        }
        let ends = ends_any_path(c)
            || (closes && closes_here(&text[i + c.len_utf8()..]))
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
        // No file is named only by its kind (`HLTV .dem files`).
        if name[..dot].is_empty() || name[..dot].ends_with(char::is_whitespace) {
            continue;
        }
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

/// The longest unit a speed is given in (`frames/s`).
const MAX_UNIT_LEN: usize = 6;

/// Whether the text of a name says that its path ended inside it and what
/// follows is something else: another path (`b to ..\`, `b to %TEMP%\`,
/// `b to \\PC\`), a count (`b (3/40)`), a speed (`b, 40 MB/s`) or "and/or".
/// `rest` starts at the name's separator. A count or a speed is written with
/// `/`: `Clips 2025\2026\` is two folders. In a path written with `/`
/// (`path_separator`) it is one only when no other `/` follows, or in
/// brackets; in one written with `\` a date (`12/25/2026`) counts too.
fn ends_before_its_separator(name: &str, rest: &str, path_separator: Option<char>) -> bool {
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
    let Some(after) = rest.strip_prefix('/') else {
        return false;
    };
    let ends_with = |unit: &str| {
        after
            .strip_prefix(unit)
            .is_some_and(|t| separator_len(t) == 0 && !t.starts_with(char::is_alphanumeric))
    };
    let count = word.trim_start_matches(['(', '[']);
    let is_number = count.starts_with(|c: char| c.is_ascii_digit())
        && count.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    let is_unit = word.len() <= MAX_UNIT_LEN && word.bytes().all(|b| b.is_ascii_alphabetic());
    let is_unit = is_unit || is_number;
    if (word == "and" && ends_with("or")) || (is_unit && ends_with("s")) {
        return true;
    }
    if !is_number {
        return false;
    }
    let Some(end) = number_end(after) else {
        return false;
    };
    if path_separator == Some('/') && !after[end..].starts_with([')', ']']) {
        let path = &after[..after.find(ends_any_path).unwrap_or(after.len())];
        return !path.contains('/');
    }
    match after[end..].strip_prefix('/') {
        Some(third) => number_end(third).is_some_and(|end| separator_len(&third[end..]) == 0),
        None => separator_len(&after[end..]) == 0,
    }
}

/// The byte length of the number `text` starts with (`40`, `10.0`), or `None`
/// when it starts with none or with a name (`2.dem`, `12_a`). The full stop
/// that ends a sentence is not the number's.
fn number_end(text: &str) -> Option<usize> {
    let len = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let number = text[..len].trim_end_matches('.');
    let is_name = text[len..].starts_with(|c: char| c.is_alphabetic() || matches!(c, '_' | '-'));
    (number.starts_with(|c: char| c.is_ascii_digit()) && !is_name).then_some(number.len())
}

/// Whether a name that starts with a file's (`a.dem and dod`) ends its path
/// there although a separator follows, because that one is another path's:
/// it is a `/` in a path written with `\`; a linking word or a mark stands
/// before the last word; a bracket opened after the file's name is still open;
/// or they are a program's options. Otherwise the name is a folder's (`ktp.zip
/// (unpacked)`).
fn ends_after_its_file(name: &str, separator: char, path_separator: Option<char>) -> bool {
    if separator == '/' && path_separator == Some('\\') {
        return true;
    }
    if name.matches('(').count() > name.matches(')').count() {
        return true;
    }
    let is_option = |word: &str| {
        word.strip_prefix(['-', '+'])
            .is_some_and(|t| t.starts_with(char::is_alphabetic))
    };
    if name.to_ascii_lowercase().contains(".exe") && name.split_whitespace().any(is_option) {
        return true;
    }
    let Some(blank) = name.rfind(char::is_whitespace) else {
        return false;
    };
    let before = name[..blank].trim_end();
    before.ends_with([',', ';', '='])
        || LINKING_WORDS.contains(&before.rsplit(char::is_whitespace).next().unwrap_or(before))
}

/// A path's last name.
struct Walked {
    name_at: usize,
    names_a_file: bool,
    /// How many names the path has.
    names: usize,
}

/// Walks the names of the path that starts with `lead` and returns its last
/// one, or `None` when it has none (a bare `D:\`).
fn walk(rest: &str, lead: &Lead, end: &End) -> Option<Walked> {
    let guessed = matches!(end, End::Guessed { .. });
    let mut at = lead.len;
    let mut last: Option<Walked> = None;
    let mut path_separator = rest[..at].chars().rfind(|c| matches!(c, '\\' | '/'));
    loop {
        let name = name_at(rest, at, lead, end);
        // A path that ended with a separator (`D:\demos\ and more`).
        if name.text.is_empty() || (guessed && name.text.starts_with(char::is_whitespace)) {
            return last;
        }
        let file = file_name(name.text);
        let here = Walked {
            name_at: at,
            names_a_file: file != FileName::No,
            names: last.map_or(0, |l| l.names) + 1,
        };
        let name_end = at + name.text.len();
        let next = name_end + name.separators;
        let Some(separator) = rest[name_end..next].chars().next() else {
            return Some(here);
        };
        let ended = guessed
            && (ends_before_its_separator(name.text, &rest[name_end..], path_separator)
                || (file == FileName::ThenText
                    && ends_after_its_file(name.text, separator, path_separator)));
        if ended {
            return Some(here);
        }
        path_separator = Some(separator);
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
            "/TAG/Bob killed Jane",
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
            (r"D:\caps\take0001 is 3/40.", "take0001 is 3/40."),
            (r"D:\caps is 5.0/10.0 GB", "caps is 5.0/10.0 GB"),
            (r"D:\caps at 3.2/s", "caps at 3.2/s"),
            (
                r"D:\Demos 12/25/2026 was scanned",
                "Demos 12/25/2026 was scanned",
            ),
        ]);
    }

    #[test]
    fn inside_quotes_the_whole_path_goes() {
        check(&[
            (r#""D:\ktp.zip (unpacked)\Jane Doe\b.dem""#, r#""b.dem""#),
            (r#""D:\My .mp4 clips\Jane\a.mp4""#, r#""a.mp4""#),
            (r#""Jane Doe\clips\a.mp4" 2 s"#, r#""a.mp4" 2 s"#),
            (r#"ran \"D:\Jane 3/40\a.dem\" now"#, r#"ran \"a.dem\" now"#),
            (r#""D:\Jane Doe\a.dem 2 s"#, r#""a.dem 2 s"#),
        ]);
    }

    #[test]
    fn quoted_text_that_is_more_than_a_path_keeps_the_rest() {
        check(&[
            (
                r#""message": "D:\\Jane\\a.dem: 3/40 done""#,
                r#""message": "a.dem: 3/40 done""#,
            ),
            (r#""D:\ is full 3/4""#, r#""D:\ is full 3/4""#),
            (r#""D:\Users\<user>\a b\c.dem""#, r#""c.dem""#),
        ]);
    }

    #[test]
    fn folders_named_with_numbers_are_no_count() {
        check(&[
            (
                r"Scanning D:\Clips 2025\2026\Jane Doe\take 1",
                "Scanning take 1",
            ),
            (r"D:\Demos 2026\12\25\Jane Doe\match", "match"),
            ("D:/KTP season 8/8/Jane Doe/a.dem", "a.dem"),
            (r"D:\KTP 8\8", "8"),
        ]);
    }

    #[test]
    fn a_folder_with_a_files_extension_in_its_name_does_not_end_the_path() {
        check(&[
            (
                r"Scanning D:\HLTV .dem files\Jane Doe\2026",
                "Scanning 2026",
            ),
            (r"D:\ktp.zip (unpacked)\Jane Doe\demos", "demos"),
            (r"D:\ktp.zip unpacked\Jane\b.dem is open", "b.dem is open"),
            ("D:/ktp.zip (unpacked)/Jane/b.dem", "b.dem"),
            (r"D:\ktp\a.dem kills/deaths", "a.dem kills/deaths"),
            (r"D:\ktp\a.dem, dod\maps\b.bsp", "a.dem, b.bsp"),
            (r"D:\ktp\a.dem to clips\b.dem", "a.dem to b.dem"),
        ]);
    }

    #[test]
    fn a_demo_named_as_the_game_does_loses_its_folders() {
        check(&[
            (
                r"demo_locate: demos/jane doe/scrim opens D:\dod\demos\jane doe\scrim.dem",
                "demo_locate: scrim opens scrim.dem",
            ),
            (
                r"demo_locate: can't find jane/week 2/scrim; tried D:\dod\jane\week 2\scrim.dem",
                "demo_locate: can't find scrim; tried scrim.dem",
            ),
            (
                "fast_load: demos/Jane Doe/scrim loaded in 2.1 s, 12/40 packets",
                "fast_load: scrim loaded in 2.1 s, 12/40 packets",
            ),
            (
                "demo_list_folders: opened dod/demos/Jane Doe/\n",
                "demo_list_folders: opened Jane Doe/\n",
            ),
            (
                r#"in place: sent "viewdemo "demos/Jane Doe/scrim"" to the running game"#,
                r#"in place: sent "viewdemo "scrim"" to the running game"#,
            ),
            (
                "demo_damage: viewdemo demos/jane doe/scrim: damaged at 3/40 (#1373)",
                "demo_damage: viewdemo scrim: damaged at 3/40 (#1373)",
            ),
            (
                r#"ran "viewdemo \"jane/scrim\"\n""#,
                r#"ran "viewdemo \"scrim\"\n""#,
            ),
            (
                "viewdemo ../../../Demos 2026/12.25 jane/scrim",
                "viewdemo scrim",
            ),
        ]);
        for text in [
            "fast_load: 12/40 packets a frame",
            "demo_locate: scrim opens nothing",
            "can't find kills/deaths",
            "viewdemo scrim",
            "viewdemo opened the window -- kills/deaths",
        ] {
            assert_eq!(cut_folder_paths(text), text);
        }
    }

    #[test]
    fn a_demo_the_game_could_not_open_loses_its_folders() {
        check(&[
            (
                "demo_list_folders: demos/jane doe/2026/scrim not loaded -- this game's list",
                "demo_list_folders: scrim not loaded -- this game's list",
            ),
            (
                "review ask: can't find demos/jane doe/scrim in the game's folders, so",
                "review ask: can't find scrim in the game's folders, so",
            ),
            (
                "can't find demos/jane doe/scrim: no such file",
                "can't find scrim: no such file",
            ),
        ]);
    }

    #[test]
    fn a_quoted_command_keeps_its_words() {
        check(&[
            (
                r#"Studio ran "exec movies/hd.cfg""#,
                r#"Studio ran "exec hd.cfg""#,
            ),
            ("dropped: `exec movies/hd.cfg`", "dropped: `exec hd.cfg`"),
            (
                r#""-game dod +exec movies/jane/a.cfg""#,
                r#""-game dod +exec a.cfg""#,
            ),
        ]);
    }

    #[test]
    fn numbered_folders_in_a_path_with_slashes_are_no_count() {
        check(&[
            ("D:/Demos 2026/12.25 jane/a.dem", "a.dem"),
            ("../../../KTP Season 8/2026 jane/scrim.dem", "scrim.dem"),
            ("D:/Demos 2026/12 December/a.dem", "a.dem"),
            (r"D:\Jane 2025/12/Jane Doe/a.dem", "a.dem"),
            ("D:/caps/take0001 done (3/40)", "take0001 done (3/40)"),
            ("D:/caps/take0001 is 3/40", "take0001 is 3/40"),
            (r#""Jane Doe/clips of Bob/a.dem""#, r#""a.dem""#),
            (r#""3/40 in a.dem""#, r#""3/40 in a.dem""#),
        ]);
    }

    #[test]
    fn a_folder_numbered_with_a_bracket_does_not_end_the_path() {
        check(&[
            (r"Scanning D:\1) Jane Doe\demos", "Scanning demos"),
            (r"D:\1) Jane scrims\week 2\a.dem", "a.dem"),
            (r"D:\Clips (old) 2) Jane\demos\match", "match"),
            (
                r"every export folder (D:\1) Jane\renders) has less",
                "every export folder (renders) has less",
            ),
            (
                r"every folder (D:\caps\3) has less",
                "every folder (3) has less",
            ),
            (
                r"(from D:\Jane\demos) and (D:\1\b) x",
                "(from demos) and (b) x",
            ),
        ]);
    }

    #[test]
    fn what_a_program_was_started_with_stays() {
        check(&[
            (
                r"D:\hlae\hlae.exe -noGui -game dod +exec dod\cfg\x.cfg",
                "hlae.exe -noGui -game dod +exec x.cfg",
            ),
            (
                r"Playing D:\Jane\a.dem (cfg dod\x.cfg)",
                "Playing a.dem (cfg x.cfg)",
            ),
            (r"D:\ktp.zip - Copy\Jane Doe\demos", "demos"),
        ]);
    }

    #[test]
    fn a_path_from_the_root_or_with_ffmpegs_colon_is_cut() {
        check(&[
            (r"in \Users\Jane\clips", "in clips"),
            (r"subtitles='D\:/Jane Doe/subs/a.ass'", "subtitles='a.ass'"),
        ]);
    }

    #[test]
    fn a_bracket_in_a_folders_name_does_not_end_the_path() {
        check(&[
            (r"[D:\Clips\[2026] scrims\Jane] ok", "[Jane] ok"),
            (r"{D:\Clips\{x} y\a.mp4}", "{a.mp4}"),
        ]);
    }

    #[test]
    fn a_network_pc_named_alone_is_replaced() {
        check(&[
            (r"can't reach \\NAS-Jane", "can't reach <network PC>"),
            (r"(\\NAS-Jane\) is off", "(<network PC>) is off"),
            (r#""\\\\NAS-Jane""#, r#""<network PC>""#),
            (r"\\NAS-Jane\demos", "demos"),
            (r"\\NAS-Jane; next", "<network PC>; next"),
            (r"\\NAS-Jane,\\NAS-Bob", "<network PC>,<network PC>"),
            (r"\\wsl$\Ubuntu\clips", "clips"),
            (r"\\Jane&Bob\clips\x", "x"),
            (r"\\NAS-Jane@SSL\DavWWWRoot\Jane clips\a.dem", "a.dem"),
            (r"\\NAS-Jane!", "<network PC>!"),
            (r"lost \\NÄS-Jane.", "lost <network PC>."),
            (r"\\nas.jane.example.com is off", "<network PC> is off"),
            (r"\\?\UNC\NAS-Jane", "<network PC>"),
            (r"\\?\UNC\NAS-Jane\a b\c.dem", "c.dem"),
        ]);
    }

    #[test]
    fn a_speed_or_and_or_after_a_folder_path_stays() {
        check(&[
            (
                r"took 3 s in D:\Caps, 40 MB/s, player Bob",
                "took 3 s in Caps, 40 MB/s, player Bob",
            ),
            (
                r"Scanning D:\Demos for KTP and/or draft demos",
                "Scanning Demos for KTP and/or draft demos",
            ),
        ]);
    }

    #[test]
    fn a_sentence_about_viewdemo_keeps_its_words() {
        use crate::messages::protocol47::{copy_made, game_convert_request};
        for (name, copy) in [
            (r"D:\Jane\scrim.dem", r"D:\Jane\copies\scrim_p48.dem"),
            ("demos/jane/scrim.dem", "demos/jane/scrim_p48.dem"),
            ("demos/jane doe/scrim.dem", "demos/jane doe/scrim_p48.dem"),
        ] {
            assert_eq!(
                cut_folder_paths(&copy_made(name, 1, copy, 0.5)),
                copy_made("scrim.dem", 1, "scrim_p48.dem", 0.5)
            );
            assert_eq!(
                cut_folder_paths(&game_convert_request(name)),
                game_convert_request("scrim.dem")
            );
        }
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
