//! Takes the Windows user name out of a problem report's text files (#934).
//!
//! The logs print paths, and a path under a profile folder names a Windows
//! account (`D:\Users\<name>\...`). The user's own profile becomes
//! `%USERPROFILE%`, however the path reaches it: with its drive, relative
//! (`dod\../../Users/<name>`, Studio's own way of naming a demo on the
//! game's drive), without a drive (`/Users/<name>`), through `\\?\`, a share
//! (`\\PC\c$\Users\<name>`), MSYS or WSL (`/c/`, `/mnt/c/`), with doubled
//! (JSON, `{:?}`) or URL-encoded (`%5C`, `%2F`) separators, or by its 8.3
//! short name. A profile kept outside `Users` (`E:\Profiles\<name>`) goes
//! in the same forms after its own folder. Another account's profile
//! folder name becomes `<user>`: under `Users` on any drive, and beside a
//! profile kept outside it where the path holds the whole way there
//! (`E:\Profiles\<other>`, #1693).
//! Crash dumps are binary and masked instead ([`super::mask`]).
//!
//! Only path forms are replaced here; [`super::user_name`] takes out the rest
//! of the user's own name. Other player names and SteamIDs stay: they are
//! public in every demo (#934's decisions). Folder paths stay too; only the name goes.

use super::identity::{ENCODED_SEPARATORS, Identity, USERS_FOLDER, flattened, percent_encoded};

/// What the user's profile folder is replaced with in a text file.
pub const PROFILE_PLACEHOLDER: &str = "%USERPROFILE%";

/// What another account's profile folder name is replaced with.
pub const OTHER_USER_PLACEHOLDER: &str = "<user>";

/// Folders beside the profiles that are not an account: kept as they are.
const SHARED_PROFILES: [&str; 4] = ["Public", "Default", "All Users", "Default User"];

/// The byte length of one separator at the start of `text`: `\`, `/`, or
/// URL-encoded `%5C` / `%2F` in any case; 0 when there is none.
pub(super) fn separator_len(text: &str) -> usize {
    match text.as_bytes().first() {
        Some(b'\\' | b'/') => 1,
        Some(b'%') => ENCODED_SEPARATORS
            .iter()
            .find(|e| {
                text.get(..3)
                    .is_some_and(|head| head.eq_ignore_ascii_case(e))
            })
            .map_or(0, |e| e.len()),
        _ => 0,
    }
}

/// The byte length of the run of separators at the start of `text` (a JSON
/// or `{:?}` path doubles its backslashes): 0 when it starts with none.
pub(super) fn separators_len(text: &str) -> usize {
    let mut len = 0;
    loop {
        let one = separator_len(&text[len..]);
        if one == 0 {
            return len;
        }
        len += one;
    }
}

fn same_letter(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

/// The byte length of `word` at the start of `text`, in any case, or `None`.
pub(super) fn match_word(text: &str, word: &str) -> Option<usize> {
    let mut chars = text.char_indices();
    for want in word.chars() {
        let (_, got) = chars.next()?;
        if !same_letter(got, want) {
            return None;
        }
    }
    Some(chars.next().map_or(text.len(), |(at, _)| at))
}

/// Whether a folder name ends before `rest`: `D:\Users\name` must not match
/// the start of `D:\Users\names` or `D:\Users\name.old`, but does match
/// before a separator, a quote, a space, the end, or a full stop that ends
/// a sentence.
fn ends_a_name(rest: &str) -> bool {
    if separator_len(rest) > 0 {
        return true;
    }
    let mut chars = rest.chars();
    match chars.next() {
        None => true,
        Some('.') => !chars.next().is_some_and(char::is_alphanumeric),
        Some(c) => !(c.is_alphanumeric() || c == '_' || c == '-' || c == '$' || c == '~'),
    }
}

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

/// The byte length of the whole profile folder (`parts`) at the start of
/// `text`, any case, with any run of separators between parts, or `None`.
/// Covers a profile kept outside `Users` too.
fn match_profile(text: &str, parts: &[&str]) -> Option<usize> {
    let end = match_folders(text, parts)?;
    ends_a_name(&text[end..]).then_some(end)
}

/// The byte length of `parts` one after another at the start of `text`, any
/// case, with any run of separators between them, or `None`.
fn match_folders(text: &str, parts: &[impl AsRef<str>]) -> Option<usize> {
    let mut pos = 0;
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            let seps = separators_len(&text[pos..]);
            if seps == 0 {
                return None;
            }
            pos += seps;
        }
        pos += match_word(&text[pos..], part.as_ref())?;
    }
    Some(pos)
}

/// How the folder a profile sits in (`Users`, or the one a profile kept
/// elsewhere sits in) is written before the name that follows it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FolderLead {
    /// A path: separators after the folder (`\Users\`, `/Users//`, `Users%5C`).
    Path,
    /// A path flattened into one folder name with `-` for each separator
    /// (`c--Users-<name>-Repos`), as some tools name a folder after a path.
    Flattened,
}

/// Whether `before` ends with `%5C` or `%2F`.
pub(super) fn ends_with_encoded_separator(before: &str) -> bool {
    let tail = before
        .len()
        .checked_sub(3)
        .and_then(|start| before.get(start..));
    tail.is_some_and(|t| ENCODED_SEPARATORS.iter().any(|e| t.eq_ignore_ascii_case(e)))
}

/// Whether `at` in `text` starts a path segment: the start, after a
/// character that can't be inside a folder name's word, or after an
/// encoded separator.
fn starts_a_segment(text: &str, at: usize) -> bool {
    let before = &text[..at];
    let Some(prev) = before.chars().next_back() else {
        return true;
    };
    if !(prev.is_alphanumeric() || prev == '_') {
        return true;
    }
    ends_with_encoded_separator(before)
}

/// `before` without the run of separators (plain or encoded) at its end.
fn trim_trailing_separators(before: &str) -> &str {
    let mut rest = before;
    loop {
        let trimmed = rest.trim_end_matches(['\\', '/']);
        if trimmed.len() < rest.len() {
            rest = trimmed;
        } else if ends_with_encoded_separator(rest) {
            rest = &rest[..rest.len() - 3];
        } else {
            return rest;
        }
    }
}

/// The letter of the drive (`C:`, or URL-encoded `C%3A`) that `head` ends
/// with, when it starts its word.
fn drive_at_the_end(head: &str) -> Option<char> {
    let colon_len = if head.ends_with(':') {
        1
    } else if head.len() >= 3
        && head
            .get(head.len() - 3..)
            .is_some_and(|t| t.eq_ignore_ascii_case("%3a"))
    {
        3
    } else {
        return None;
    };
    let mut chars = head[..head.len() - colon_len].chars().rev();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?;
    chars
        .next()
        .is_none_or(|c| !c.is_alphanumeric())
        .then_some(letter)
}

/// The letter of the drive whose root `before` ends at, so a `Users` folder
/// after it is the profiles folder: `C:\`, `\\?\C:\`, `C%3A%5C`, MSYS's and
/// WSL's `/c/` and `/mnt/c/`, or a share's `\\PC\c$\`. Only there is the
/// next folder taken as another account's: `github.com/users/<name>` or a
/// game's `dod\users\maps` is not a profile.
fn drive_before(before: &str) -> Option<char> {
    let head = trim_trailing_separators(before);
    if head.len() == before.len() {
        return None;
    }
    if let Some(letter) = drive_at_the_end(head) {
        return Some(letter);
    }
    let segment = head.rsplit(['\\', '/']).next().unwrap_or(head);
    let mut chars = segment.chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?;
    let is_drive = match chars.as_str() {
        "$" => true,
        "" => is_msys_drive(&head[..head.len() - segment.len()]),
        _ => false,
    };
    is_drive.then_some(letter)
}

/// Whether `before` ends where a path starts: nothing, or a character that
/// can't be inside a path (a space, a quote, `=`).
fn starts_a_path(before: &str) -> bool {
    before.chars().next_back().is_none_or(|c| {
        !(c.is_alphanumeric() || matches!(c, '.' | ':' | '_' | '-' | '$' | '~' | '%'))
    })
}

/// Folders whose one-letter subfolder is a Windows drive: WSL's `/mnt/c/`
/// and Cygwin's `/cygdrive/c/`.
const DRIVE_MOUNT_FOLDERS: [&str; 2] = ["mnt", "cygdrive"];

/// Whether a one-letter folder after `above` is MSYS's, WSL's or Cygwin's
/// drive: the first folder of a path (`/c/`, `-I/c/`, `file:///c/`,
/// `host:/c/`), or the one after `mnt` or `cygdrive` anywhere
/// (`\\wsl.localhost\<distro>\mnt\c\`). A one-letter folder deeper in a
/// path (`D:/x/users/maps`) is an ordinary folder (#1621).
fn is_msys_drive(above: &str) -> bool {
    let root = trim_trailing_separators(above);
    if root.len() == above.len() {
        return false;
    }
    starts_a_path(root)
        || ends_with_scheme_or_host(root)
        || ends_with_flag(root)
        || ends_with_drive_mount_folder(root)
}

/// Whether `root` ends with a scheme or a host and its `:` (`file:`,
/// `host:`, `nas.local:`) that starts a path: two or more characters, so
/// not a drive's letter (`D:`).
fn ends_with_scheme_or_host(root: &str) -> bool {
    let Some(head) = root.strip_suffix(':') else {
        return false;
    };
    let word = head.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    head.len() - word.len() >= 2 && starts_a_path(word)
}

/// Whether `root` ends with a command-line flag that a path follows
/// directly (`-I`, `--include`).
fn ends_with_flag(root: &str) -> bool {
    let head = root.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    if head.len() == root.len() || !head.ends_with('-') {
        return false;
    }
    starts_a_path(head.trim_end_matches('-'))
}

/// Whether `root` ends with a [`DRIVE_MOUNT_FOLDERS`] folder that starts a
/// segment.
fn ends_with_drive_mount_folder(root: &str) -> bool {
    DRIVE_MOUNT_FOLDERS.iter().any(|folder| {
        let Some(at) = root.len().checked_sub(folder.len()) else {
            return false;
        };
        let above = root.get(..at).unwrap_or_default();
        root.get(at..)
            .is_some_and(|t| t.eq_ignore_ascii_case(folder))
            && (trim_trailing_separators(above).len() < above.len() || starts_a_path(above))
    })
}

/// The byte length of the `folder` segment (`Users`, or the folder a
/// profile kept elsewhere sits in) and the separators after it at the start
/// of `rest`, and how it is written; `None` when `rest` doesn't start one.
/// `prev` is the character before `rest`.
fn folder_lead(rest: &str, prev: Option<char>, folder: &str) -> Option<(usize, FolderLead)> {
    let len = match_word(rest, folder)?;
    let tail = &rest[len..];
    let seps = separators_len(tail);
    if seps > 0 {
        return Some((len + seps, FolderLead::Path));
    }
    let flattened = prev == Some('-') && tail.starts_with('-') && !tail.starts_with("--");
    flattened.then_some((len + 1, FolderLead::Flattened))
}

/// The byte length of the user's own folder name (or its short name, or
/// either URL-encoded, or after a flattened lead flattened too) at the
/// start of `rest`, when it ends there.
fn own_name_len(rest: &str, targets: &Targets<'_>, lead: FolderLead) -> Option<usize> {
    let flat: &[String] = if lead == FolderLead::Flattened {
        &targets.flat_names
    } else {
        &[]
    };
    targets.names.iter().chain(flat).find_map(|name| {
        let len = match_word(rest, name)?;
        let after = &rest[len..];
        let ends = ends_a_name(after) || (lead == FolderLead::Flattened && after.starts_with('-'));
        ends.then_some(len)
    })
}

/// Whether `name` starts with a shared profile folder that ends there
/// (`All Users.` at the end of a sentence).
fn starts_with_shared_profile(name: &str) -> bool {
    SHARED_PROFILES.iter().any(|shared| {
        name.get(..shared.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(shared))
            && !name[shared.len()..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

/// The byte length of another account's folder name at the start of
/// `rest`: up to the next separator, or, when no separator follows (the
/// path ends in a sentence), up to the first space or punctuation. `None`
/// for a shared profile folder (`Public`), a variable (`%USERNAME%`), a
/// placeholder, `.`, `..` or nothing.
fn other_user_len(rest: &str) -> Option<usize> {
    let mut end = rest.len();
    let mut ends_at_separator = false;
    for (at, c) in rest.char_indices() {
        if separator_len(&rest[at..]) > 0 {
            end = at;
            ends_at_separator = true;
            break;
        }
        if matches!(c, '"' | '\'' | '<' | '>' | '|' | '*' | '?' | ':') || c.is_control() {
            end = at;
            break;
        }
    }
    let mut name = &rest[..end];
    if starts_with_shared_profile(name) {
        return None;
    }
    if !ends_at_separator {
        if let Some(cut) = name.find([' ', ',', ';', ')', ']', '}']) {
            name = &name[..cut];
        }
        name = name.trim_end_matches('.');
    }
    let shared = SHARED_PROFILES.iter().any(|s| s.eq_ignore_ascii_case(name));
    let skip = name.is_empty()
        || shared
        || matches!(name, "." | "..")
        || name.starts_with(['%', '<'])
        || name.starts_with(char::is_whitespace);
    (!skip).then_some(name.len())
}

/// The byte length of the profile's `drive` (`C:` and its separators) at
/// the end of `before`, so `D:\Users\<short name>` becomes the placeholder
/// whole; 0 when `before` doesn't end with it.
fn drive_len_before(before: &str, drive: &str) -> usize {
    let trimmed = before.trim_end_matches(['\\', '/']);
    if trimmed.len() == before.len() || !drive.ends_with(':') {
        return 0;
    }
    let Some(start) = trimmed.len().checked_sub(drive.len()) else {
        return 0;
    };
    // `start` can fall inside a multi-byte character before the path
    // (`日` right before `/Users/<name>`): `get` then finds nothing, where a
    // slice would panic and, in a release build, close Studio (#1621).
    let is_drive = trimmed
        .get(start..)
        .is_some_and(|t| t.eq_ignore_ascii_case(drive));
    let starts_a_word = trimmed.get(..start).is_some_and(|head| {
        head.chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric())
    });
    if is_drive && starts_a_word {
        before.len() - start
    } else {
        0
    }
}

/// What replaces the text around `at`: `back` bytes before it (the
/// profile's drive) and `len` bytes from it.
struct Replacement {
    back: usize,
    len: usize,
    with: String,
}

/// Where the folder that holds the profile starts.
#[derive(Clone, Copy)]
enum ProfilesRoot {
    /// On the drive with this letter.
    Drive(char),
    /// On a network share: its first folder is the PC that shares it.
    Network,
}

/// The folder that holds the profile, by the whole way to it: another folder
/// in it is taken for another account's (#1693).
struct ProfilesFolder {
    root: ProfilesRoot,
    /// The folders from the root on, in each form a log can write them: as
    /// they are, with the last one's 8.3 short name, and URL-encoded.
    ways: Vec<Vec<String>>,
}

impl ProfilesFolder {
    /// `None` for a profile right on a drive or a PC, where the folders beside
    /// it are any program's.
    fn new(parts: &[&str], home_short: Option<&str>) -> Option<Self> {
        // `\\?\E:\...` is the same place as `E:\...`.
        let parts = parts
            .strip_prefix(&["?", "UNC"])
            .or_else(|| parts.strip_prefix(&["?"]))
            .unwrap_or(parts);
        let (_, above) = parts.split_last()?;
        let (first, after_first) = above.split_first()?;
        let last = after_first.last()?;
        let (root, folders) = match first.strip_suffix(':') {
            Some(letter) => (ProfilesRoot::Drive(letter.chars().next()?), after_first),
            None => (ProfilesRoot::Network, above),
        };
        let way = |last: &str| -> Vec<String> {
            let before_last = &folders[..folders.len() - 1];
            before_last
                .iter()
                .copied()
                .chain([last])
                .map(str::to_string)
                .collect()
        };
        let mut ways = vec![way(last)];
        ways.extend(home_short.map(way));
        let encoded: Vec<String> = folders
            .iter()
            .map(|f| percent_encoded(f).unwrap_or_else(|| f.to_string()))
            .collect();
        if encoded != ways[0] {
            ways.push(encoded);
        }
        Some(Self { root, ways })
    }

    /// The byte length of the way to this folder at `at` in `text` and the
    /// separators after it, or `None`.
    fn len_at(&self, text: &str, at: usize) -> Option<usize> {
        let (before, rest) = text.split_at(at);
        let end = self.ways.iter().find_map(|way| match_folders(rest, way))?;
        let separators = separators_len(&rest[end..]);
        // The way back last: over a long run of separators it is a long one.
        let is_whole_way = separators > 0
            && match self.root {
                ProfilesRoot::Drive(letter) => {
                    drive_before(before).is_some_and(|d| d.eq_ignore_ascii_case(&letter))
                }
                ProfilesRoot::Network => follows_a_network_root(before),
            };
        is_whole_way.then_some(end + separators)
    }
}

/// Whether `before` ends with the separators a network path starts with, so a
/// PC's name comes next: `\\`, `smb://`, `file:////` or `\\?\UNC\`. A doubled
/// separator inside a path (`C:\\server`) is not one.
fn follows_a_network_root(before: &str) -> bool {
    let head = trim_trailing_separators(before);
    let separators = before.len() - head.len();
    if separators >= 2
        && (starts_a_path(head) || ends_with_scheme_or_host(head) || ends_with_flag(head))
    {
        return true;
    }
    let long_path = head
        .len()
        .checked_sub("UNC".len())
        .and_then(|at| head.split_at_checked(at))
        .filter(|(_, unc)| unc.eq_ignore_ascii_case("UNC"));
    separators > 0
        && long_path.is_some_and(|(lead, _)| {
            let root = trim_trailing_separators(lead);
            root.len() < lead.len() && root.ends_with('?')
        })
}

/// What the scrub looks for: the profile's parts and every name its folder
/// goes by.
struct Targets<'a> {
    parts: Vec<&'a str>,
    /// The profile's name and short name, and their URL-encoded forms
    /// (`Jane%20Someone`).
    names: Vec<String>,
    /// The names as a flattened path writes them (`john-smith`), where
    /// that differs: only matched after a flattened lead.
    flat_names: Vec<String>,
    /// The folder the profile sits in when it is not `Users` (a redirected
    /// or domain profile, `E:\Profiles\<name>`), and its 8.3 short name:
    /// the user's own name after either goes too, however the path reaches
    /// it (#1621). For a profile right on a drive (`E:\<name>`), the forms
    /// its drive takes outside a plain path: MSYS's, WSL's and Cygwin's
    /// one-letter folder (`/e/`) and URL-encoded `E%3A`.
    home_folders: Vec<String>,
    /// A profile right on a drive as a flattened path starts it (`e--`).
    flat_drive: Option<String>,
    profiles_folder: Option<ProfilesFolder>,
}

impl<'a> Targets<'a> {
    fn new(parts: Vec<&'a str>, identity: &'a Identity) -> Self {
        let own: Vec<&str> = parts
            .last()
            .copied()
            .into_iter()
            .chain(identity.short_name.as_deref())
            .collect();
        let mut names: Vec<String> = own.iter().map(|n| n.to_string()).collect();
        // Each case form encoded: `%C3%A9` and `%C3%89` differ in their
        // digits, not only in case.
        for name in &own {
            for form in [name.to_string(), name.to_lowercase(), name.to_uppercase()] {
                if let Some(encoded) = percent_encoded(&form)
                    && !names.contains(&encoded)
                {
                    names.push(encoded);
                }
            }
        }
        let flat_names = own
            .iter()
            .map(|n| flattened(n))
            .filter(|f| !own.contains(&f.as_str()))
            .collect();
        let home_folders = identity
            .home_folder()
            .into_iter()
            .chain(identity.home_short.as_deref())
            .map(str::to_string)
            .chain(identity.profile_drive_leads())
            .collect();
        Self {
            profiles_folder: ProfilesFolder::new(&parts, identity.home_short.as_deref()),
            parts,
            names,
            flat_names,
            home_folders,
            flat_drive: identity.profile_drive_flattened(),
        }
    }

    /// The profile's drive, which only names the profile right before
    /// `Users` or, when the profile is `<drive>\<folder>\<name>`, right
    /// before its own folder; `""` otherwise.
    fn drive_before_home_folder(&self) -> &'a str {
        if self.parts.len() == 3 {
            self.parts[0]
        } else {
            ""
        }
    }
}

/// The replacement for the user's own folder name after the profile's own
/// folder kept outside `Users` (all of it, and its drive, become the
/// placeholder).
fn replace_home_folder_path(text: &str, at: usize, targets: &Targets<'_>) -> Option<Replacement> {
    let before = &text[..at];
    let rest = &text[at..];
    let flat_drive = targets.flat_drive.as_deref().and_then(|prefix| {
        let len = match_word(rest, prefix)?;
        Some((len, FolderLead::Flattened))
    });
    let mut leads = targets
        .home_folders
        .iter()
        .filter_map(|folder| folder_lead(rest, before.chars().next_back(), folder))
        .chain(flat_drive);
    leads.find_map(|(lead_len, lead)| {
        let len = own_name_len(&rest[lead_len..], targets, lead)?;
        Some(Replacement {
            back: drive_len_before(before, targets.drive_before_home_folder()),
            len: lead_len + len,
            with: PROFILE_PLACEHOLDER.to_string(),
        })
    })
}

/// The replacement for a `Users` segment at `at` followed by the user's own
/// folder name (all of it, and the profile's drive before it, become the
/// placeholder) or another account's (only that name becomes `<user>`).
fn replace_users_path(text: &str, at: usize, targets: &Targets<'_>) -> Option<Replacement> {
    let before = &text[..at];
    let rest = &text[at..];
    let (lead_len, lead) = folder_lead(rest, before.chars().next_back(), USERS_FOLDER)?;
    let after = &rest[lead_len..];
    if let Some(len) = own_name_len(after, targets, lead) {
        return Some(Replacement {
            back: drive_len_before(before, targets.parts[0]),
            len: lead_len + len,
            with: PROFILE_PLACEHOLDER.to_string(),
        });
    }
    // Another account's name is only taken from a profiles folder: a
    // flattened name has no end we can trust, `Users` after a space can be
    // the end of `All Users`, and a `users` folder elsewhere is not one.
    if lead == FolderLead::Flattened || drive_before(before).is_none() {
        return None;
    }
    let len = other_user_len(after)?;
    Some(Replacement {
        back: 0,
        len: lead_len + len,
        with: format!("{}{OTHER_USER_PLACEHOLDER}", &rest[..lead_len]),
    })
}

/// The replacement for another account's folder beside the profile, where the
/// whole way there starts at `at` (only its name becomes `<user>`).
fn replace_folder_beside_profile(
    text: &str,
    at: usize,
    targets: &Targets<'_>,
) -> Option<Replacement> {
    let lead_len = targets.profiles_folder.as_ref()?.len_at(text, at)?;
    let (lead, after) = text[at..].split_at(lead_len);
    // The user's own is no other account's: the rules after this one take it
    // with the folder right before it, but for a profile deeper under `Users`
    // written without its drive's letter and colon, where the logs' next pass
    // (`user_name`) takes the name.
    if own_name_len(after, targets, FolderLead::Path).is_some() {
        return None;
    }
    let len = other_user_len(after)?;
    Some(Replacement {
        back: 0,
        len: lead_len + len,
        with: format!("{lead}{OTHER_USER_PLACEHOLDER}"),
    })
}

/// The replacement that starts at `at`, if any: the whole profile folder,
/// or the folder that holds the profiles and a name after it.
fn replacement_at(text: &str, at: usize, targets: &Targets<'_>) -> Option<Replacement> {
    if let Some(len) = match_profile(&text[at..], &targets.parts) {
        return Some(Replacement {
            back: 0,
            len,
            with: PROFILE_PLACEHOLDER.to_string(),
        });
    }
    if !starts_a_segment(text, at) {
        return None;
    }
    // Beside the profile first: `Users` can be higher up on the way there
    // (`D:\Users\Corp\<other>`), where the folder after it is no account.
    replace_folder_beside_profile(text, at, targets)
        .or_else(|| replace_users_path(text, at, targets))
        .or_else(|| replace_home_folder_path(text, at, targets))
}

/// `text` with every path to the user's profile folder replaced by
/// [`PROFILE_PLACEHOLDER`] and another account's folder name by
/// [`OTHER_USER_PLACEHOLDER`], in any case and any separator form (see the
/// module's comment). Text with no such path comes back unchanged; so does
/// all text when the profile is only a drive.
pub fn scrub_text(text: &str, identity: &Identity) -> String {
    let Some(parts) = profile_parts(&identity.profile) else {
        return text.to_string();
    };
    let targets = Targets::new(parts, identity);
    let mut out = String::with_capacity(text.len());
    let mut copied_to = 0;
    let mut at = 0;
    while at < text.len() {
        if let Some(r) = replacement_at(text, at, &targets) {
            // Never reach back into text already replaced.
            let start = at - r.back.min(at - copied_to);
            out.push_str(&text[copied_to..start]);
            out.push_str(&r.with);
            at += r.len;
            copied_to = at;
            continue;
        }
        at += text[at..].chars().next().map_or(1, char::len_utf8);
    }
    out.push_str(&text[copied_to..]);
    out
}

#[cfg(test)]
#[path = "scrub_tests.rs"]
mod tests;
