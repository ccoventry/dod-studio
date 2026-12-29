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
fn match_folders(text: &str, parts: &[&str]) -> Option<usize> {
    let mut pos = 0;
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            let seps = separators_len(&text[pos..]);
            if seps == 0 {
                return None;
            }
            pos += seps;
        }
        pos += match_word(&text[pos..], part)?;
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
/// placeholder or nothing.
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
struct ProfilesFolder<'a> {
    root: ProfilesRoot,
    folders: Vec<&'a str>,
    /// The same, with the last folder's 8.3 short name.
    short_folders: Option<Vec<&'a str>>,
}

impl<'a> ProfilesFolder<'a> {
    /// `None` for a profile right on a drive or a PC, where the folders beside
    /// it are any program's.
    fn new(parts: &[&'a str], home_short: Option<&'a str>) -> Option<Self> {
        let (_, above) = parts.split_last()?;
        let (first, on_drive) = above.split_first()?;
        let last_of = |folders: &[&'a str]| (!folders.is_empty()).then(|| folders.to_vec());
        let (root, folders) = match first.strip_suffix(':') {
            Some(letter) => (
                ProfilesRoot::Drive(letter.chars().next()?),
                last_of(on_drive)?,
            ),
            None if on_drive.is_empty() => return None,
            None => (ProfilesRoot::Network, above.to_vec()),
        };
        let short_folders = home_short.map(|short| {
            let mut folders = folders.clone();
            folders.pop();
            folders.push(short);
            folders
        });
        Some(Self {
            root,
            folders,
            short_folders,
        })
    }

    /// The byte length of the way to this folder at `at` in `text` and the
    /// separators after it, or `None`.
    fn len_at(&self, text: &str, at: usize) -> Option<usize> {
        let (before, rest) = text.split_at(at);
        let starts_here = match self.root {
            ProfilesRoot::Drive(letter) => {
                drive_before(before).is_some_and(|d| d.eq_ignore_ascii_case(&letter))
            }
            ProfilesRoot::Network => before.len() - trim_trailing_separators(before).len() >= 2,
        };
        if !starts_here {
            return None;
        }
        let end = std::iter::once(&self.folders)
            .chain(&self.short_folders)
            .find_map(|folders| match_folders(rest, folders))?;
        let separators = separators_len(&rest[end..]);
        (separators > 0).then_some(end + separators)
    }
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
    profiles_folder: Option<ProfilesFolder<'a>>,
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
    // The user's own goes with the folder right before it.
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
    replace_users_path(text, at, targets)
        .or_else(|| replace_home_folder_path(text, at, targets))
        .or_else(|| replace_folder_beside_profile(text, at, targets))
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
mod tests {
    use super::*;

    const PROFILE: &str = r"D:\Users\Name";

    fn scrub(text: &str) -> String {
        scrub_text(text, &Identity::from_profile(PROFILE))
    }

    #[test]
    fn a_backslash_path_becomes_the_placeholder() {
        assert_eq!(
            scrub(r"saved D:\Users\Name\Videos\a.mp4"),
            r"saved %USERPROFILE%\Videos\a.mp4"
        );
    }

    #[test]
    fn a_forward_slash_path_in_another_case_is_replaced_too() {
        assert_eq!(
            scrub("opened d:/users/NAME/Desktop/x.dem"),
            "opened %USERPROFILE%/Desktop/x.dem"
        );
    }

    #[test]
    fn a_debug_printed_path_with_doubled_backslashes_is_replaced() {
        assert_eq!(
            scrub(r#"path: "D:\\Users\\Name\\AppData""#),
            r#"path: "%USERPROFILE%\\AppData""#
        );
    }

    #[test]
    fn a_longer_name_that_starts_the_same_is_another_account() {
        assert_eq!(
            scrub(r"D:\Users\Names\a and D:\Users\Name.old\b"),
            r"D:\Users\<user>\a and D:\Users\<user>\b"
        );
    }

    #[test]
    fn the_profile_itself_at_the_end_of_a_sentence_is_replaced() {
        assert_eq!(scrub(r"Home is D:\Users\Name."), "Home is %USERPROFILE%.");
    }

    #[test]
    fn every_occurrence_on_a_line_is_replaced() {
        assert_eq!(
            scrub(r"D:\Users\Name\a -> D:/Users/name/b"),
            r"%USERPROFILE%\a -> %USERPROFILE%/b"
        );
    }

    #[test]
    fn text_around_non_ascii_letters_survives() {
        assert_eq!(
            scrub(r"Spieler Jürgen in D:\Users\Name\dod — ok"),
            r"Spieler Jürgen in %USERPROFILE%\dod — ok"
        );
    }

    #[test]
    fn a_non_ascii_user_name_matches_in_any_case() {
        assert_eq!(
            scrub_text(
                r"D:\USERS\JOSÉ\x",
                &Identity::from_profile(r"D:\Users\josé")
            ),
            r"%USERPROFILE%\x"
        );
    }

    #[test]
    fn a_profile_that_is_only_a_drive_replaces_nothing() {
        let text = r"C:\Games\x and D:\Users\Other\y";
        assert_eq!(scrub_text(text, &Identity::from_profile(r"D:\")), text);
        assert_eq!(scrub_text(text, &Identity::from_profile("")), text);
    }

    #[test]
    fn player_names_and_steam_ids_are_kept() {
        let line = "m00cat (STEAM_0:1:6155141) killed Name";
        assert_eq!(scrub(line), line);
    }

    #[test]
    fn a_name_outside_a_folder_path_is_left_for_the_next_pass() {
        let line =
            r"[hooks] spray: built name_teamwork.png; clip wh_ply3_m1_h1_Name_r10_6k_10.0.avi";
        assert_eq!(scrub(line), line);
    }

    // The shapes below are taken from real logs, with a made-up name.

    #[test]
    fn studios_relative_viewdemo_path_is_replaced() {
        assert_eq!(
            scrub(
                r#"[preview] in place: sent "viewdemo "../../../../../../Users/Name/Downloads/scrim.dem"" to the running game"#
            ),
            r#"[preview] in place: sent "viewdemo "../../../../../../%USERPROFILE%/Downloads/scrim.dem"" to the running game"#
        );
    }

    #[test]
    fn a_relative_path_after_the_games_folder_is_replaced() {
        assert_eq!(
            scrub(
                r"Analysis server: the game asked for C:\Program Files (x86)\Steam\steamapps\common\Half-Life\dod\../../../../../../Users/Name/Downloads/a.dem"
            ),
            r"Analysis server: the game asked for C:\Program Files (x86)\Steam\steamapps\common\Half-Life\dod\../../../../../../%USERPROFILE%/Downloads/a.dem"
        );
    }

    #[test]
    fn a_hook_line_with_an_unquoted_relative_path_is_replaced() {
        assert_eq!(
            scrub(r"remote: Studio ran viewdemo ../../../../../../Users/name/Downloads/x"),
            r"remote: Studio ran viewdemo ../../../../../../%USERPROFILE%/Downloads/x"
        );
    }

    #[test]
    fn a_path_with_its_drive_taken_off_is_replaced() {
        assert_eq!(
            scrub(r"fast_load: load /Users/Name/AppData/Local/Temp/x.dem"),
            r"fast_load: load /%USERPROFILE%/AppData/Local/Temp/x.dem"
        );
    }

    #[test]
    fn a_json_path_with_doubled_backslashes_and_no_drive_is_replaced() {
        assert_eq!(
            scrub(r#"{"out":"\\Users\\Name\\Videos"}"#),
            r#"{"out":"\\%USERPROFILE%\\Videos"}"#
        );
    }

    #[test]
    fn a_url_encoded_path_is_replaced() {
        assert_eq!(
            scrub("file=C%3A%5CUsers%5CName%5Cx and %2fusers%2fname%2fy"),
            "file=C%3A%5C%USERPROFILE%%5Cx and %2f%USERPROFILE%%2fy"
        );
    }

    #[test]
    fn msys_wsl_unc_and_long_path_forms_are_replaced() {
        assert_eq!(scrub("/c/Users/Name/x"), "/c/%USERPROFILE%/x");
        assert_eq!(scrub("/mnt/c/Users/Name/x"), "/mnt/c/%USERPROFILE%/x");
        assert_eq!(scrub(r"\\?\D:\Users\Name\x"), r"\\?\%USERPROFILE%\x");
        assert_eq!(scrub(r"\\PC\c$\Users\Name\x"), r"\\PC\c$\%USERPROFILE%\x");
        assert_eq!(
            scrub(r"\Device\HarddiskVolume3\Users\Name\x"),
            r"\Device\HarddiskVolume3\%USERPROFILE%\x"
        );
    }

    #[test]
    fn a_path_without_a_separator_before_users_is_replaced() {
        assert_eq!(
            scrub(r#""Users/Name/Downloads""#),
            r#""%USERPROFILE%/Downloads""#
        );
    }

    #[test]
    fn a_path_flattened_into_a_folder_name_is_replaced() {
        assert_eq!(
            scrub(r"Temp\claude\c--Users-Name-Repos-x\scratch"),
            r"Temp\claude\c--%USERPROFILE%-Repos-x\scratch"
        );
    }

    #[test]
    fn the_short_name_is_replaced_with_its_drive() {
        let identity = Identity {
            short_name: Some("NAMESO~1".to_string()),
            ..Identity::from_profile(r"D:\Users\Name Someone")
        };
        assert_eq!(
            scrub_text(r"temp D:\Users\NAMESO~1\AppData\Local\Temp\x", &identity),
            r"temp %USERPROFILE%\AppData\Local\Temp\x"
        );
        assert_eq!(
            scrub_text(r"D:\Users\Name Someone\x", &identity),
            r"%USERPROFILE%\x"
        );
    }

    #[test]
    fn another_accounts_profile_name_becomes_user() {
        assert_eq!(
            scrub(r"D:\Users\Other\Desktop\a.dem"),
            r"D:\Users\<user>\Desktop\a.dem"
        );
        assert_eq!(scrub(r"D:\Users\Other Person\x"), r"D:\Users\<user>\x");
        assert_eq!(
            scrub(r"home is D:\Users\other."),
            r"home is D:\Users\<user>."
        );
        assert_eq!(scrub(r"D:\Users\other is gone"), r"D:\Users\<user> is gone");
    }

    #[test]
    fn a_users_folder_that_is_not_the_profiles_folder_is_kept() {
        for text in [
            "https://github.com/users/someone/projects",
            r"D:\Games\dod\users\maps\x.bsp",
            "group:users/admins",
        ] {
            assert_eq!(scrub(text), text);
        }
    }

    #[test]
    fn another_account_after_a_share_msys_or_long_path_root_becomes_user() {
        assert_eq!(scrub(r"\\PC\c$\Users\Other\x"), r"\\PC\c$\Users\<user>\x");
        assert_eq!(scrub("/mnt/c/Users/Other/x"), "/mnt/c/Users/<user>/x");
        assert_eq!(scrub(r"\\?\D:\Users\Other\x"), r"\\?\D:\Users\<user>\x");
        assert_eq!(
            scrub("D%3A%5CUsers%5COther%5Cx"),
            "D%3A%5CUsers%5C<user>%5Cx"
        );
    }

    #[test]
    fn all_users_at_the_end_of_a_sentence_is_kept() {
        let text = r"It is in D:\Users\All Users.";
        assert_eq!(scrub(text), text);
    }

    #[test]
    fn shared_profile_folders_are_kept() {
        let text =
            r"D:\Users\Public\a D:\Users\Default\b D:\Users\All Users\c D:\Users\Default User\d";
        assert_eq!(scrub(text), text);
    }

    #[test]
    fn a_profile_outside_users_is_replaced_without_its_drive_and_relative() {
        let identity = Identity::from_profile(r"E:\Profiles\Jane");
        let cases = [
            (r"E:\Profiles\Jane\x", r"%USERPROFILE%\x"),
            (
                "load /Profiles/Jane/AppData/x.dem",
                "load /%USERPROFILE%/AppData/x.dem",
            ),
            (
                r"dod\../../../Profiles/jane/Downloads/a.dem",
                r"dod\../../../%USERPROFILE%/Downloads/a.dem",
            ),
            (
                r#"{"p":"\\Profiles\\JANE\\x"}"#,
                r#"{"p":"\\%USERPROFILE%\\x"}"#,
            ),
            ("Profiles%5CJane%5Cx", "%USERPROFILE%%5Cx"),
            (
                r"Temp\c--Profiles-Jane-Repos\x",
                r"Temp\c--%USERPROFILE%-Repos\x",
            ),
        ];
        for (text, want) in cases {
            assert_eq!(scrub_text(text, &identity), want, "{text}");
        }
    }

    #[test]
    fn another_account_beside_a_profile_outside_users_becomes_user() {
        let identity = Identity {
            home_short: Some("PROFIL~1".to_string()),
            ..Identity::from_profile(r"E:\Corp\Profiles\Jane")
        };
        for (text, want) in [
            (
                r"E:\Corp\Profiles\Other\x and E:\Corp\Profiles\Janet\x",
                r"E:\Corp\Profiles\<user>\x and E:\Corp\Profiles\<user>\x",
            ),
            (
                "e:/corp//PROFILES/Other One/x",
                "e:/corp//PROFILES/<user>/x",
            ),
            (
                r#"{"p":"E:\\Corp\\Profiles\\Other"}"#,
                r#"{"p":"E:\\Corp\\Profiles\\<user>"}"#,
            ),
            (
                "E%3A%5CCorp%5CProfiles%5COther%5Cx",
                "E%3A%5CCorp%5CProfiles%5C<user>%5Cx",
            ),
            (
                "/mnt/e/Corp/Profiles/Other/x",
                "/mnt/e/Corp/Profiles/<user>/x",
            ),
            (
                r"\\BOX7\e$\Corp\Profiles\Other\x",
                r"\\BOX7\e$\Corp\Profiles\<user>\x",
            ),
            (r"E:\Corp\PROFIL~1\OTHER~1\x", r"E:\Corp\PROFIL~1\<user>\x"),
            (
                "/e/Corp/Profiles/Jane/x, /e/Corp/Profiles/Other",
                "/e/Corp/%USERPROFILE%/x, /e/Corp/Profiles/<user>",
            ),
        ] {
            assert_eq!(scrub_text(text, &identity), want, "{text}");
        }
        for (profile, text, want) in [
            (
                r"\\server\home\jane",
                r"\\server\home\other\x",
                r"\\server\home\<user>\x",
            ),
            (
                r"D:\Corp\Users\Jane",
                r"D:\Corp\Users\Other\x",
                r"D:\Corp\Users\<user>\x",
            ),
        ] {
            let identity = Identity::from_profile(profile);
            assert_eq!(scrub_text(text, &identity), want, "{text}");
        }
    }

    #[test]
    fn a_folder_that_is_no_account_beside_a_profile_outside_users_stays() {
        for (profile, texts) in [
            (
                r"E:\Profiles\Jane",
                [
                    r"E:\Profiles\Public\x E:\Profiles\Default\y",
                    // Nothing says that this is the profiles folder.
                    r"/profiles/other/x dod\profiles\other\x",
                    r"F:\Profiles\Other\x E:\Games\Profiles\Other\x",
                    r"E:\Profiles E:\Profiles\ E:\Profiles2\Other\x",
                ],
            ),
            // Right on a drive or a share, any program's folder is beside it.
            (
                r"E:\Jane",
                [
                    r"E:\Games\x",
                    r"E:\Users.old\x",
                    "/e/Games/x",
                    r"\\BOX7\e$\Games",
                ],
            ),
            (
                r"\\server\jane",
                [
                    r"\\server\games\x",
                    r"\\server\x",
                    "//server/games",
                    r"C:\server\x",
                ],
            ),
        ] {
            let identity = Identity::from_profile(profile);
            for text in texts {
                assert_eq!(scrub_text(text, &identity), text);
            }
        }
        let identity = Identity::from_profile(r"E:\Profiles\Jane");
        assert_eq!(scrub_text("jane said hi", &identity), "jane said hi");
    }

    #[test]
    fn a_profile_outside_users_takes_its_short_name_with_its_drive() {
        let identity = Identity {
            short_name: Some("JANESO~1".to_string()),
            ..Identity::from_profile(r"E:\Profiles\Jane Someone")
        };
        assert_eq!(
            scrub_text(r"temp E:\Profiles\JANESO~1\Temp\x", &identity),
            r"temp %USERPROFILE%\Temp\x"
        );
    }

    #[test]
    fn a_one_letter_folder_before_users_is_not_a_drive() {
        for text in [
            r"D:/x/users/maps/y",
            r"D:\Games\x\users\maps\y",
            "a/b/users/c",
        ] {
            assert_eq!(scrub(text), text);
        }
        assert_eq!(scrub(r#""/c/Users/Other/x""#), r#""/c/Users/<user>/x""#);
        assert_eq!(scrub("cd /mnt/d/Users/Other"), "cd /mnt/d/Users/<user>");
    }

    #[test]
    fn a_flattened_path_hides_a_name_with_a_dot_or_a_space() {
        for (profile, text, want) in [
            (
                r"D:\Users\john.smith",
                r"Temp\c--Users-john-smith-Repos-x",
                r"Temp\c--%USERPROFILE%-Repos-x",
            ),
            (
                r"D:\Users\Jane Someone",
                r"Temp\c--Users-Jane-Someone-Repos-x",
                r"Temp\c--%USERPROFILE%-Repos-x",
            ),
        ] {
            assert_eq!(scrub_text(text, &Identity::from_profile(profile)), want);
        }
        // Only after a flattened lead: a path keeps a different account.
        assert_eq!(
            scrub_text(
                r"D:\Users\john-smith\x",
                &Identity::from_profile(r"D:\Users\john.smith")
            ),
            r"D:\Users\<user>\x"
        );
    }

    #[test]
    fn a_url_encoded_name_with_a_space_is_replaced_without_a_drive() {
        let identity = Identity::from_profile(r"D:\Users\Jane Someone");
        assert_eq!(
            scrub_text("GET /Users/Jane%20Someone/x", &identity),
            "GET /%USERPROFILE%/x"
        );
        assert_eq!(
            scrub_text("D%3A%5CUsers%5CJane%20Someone%5Cx", &identity),
            "D%3A%5C%USERPROFILE%%5Cx"
        );
    }

    #[test]
    fn another_account_after_a_cygwin_wsl_url_host_or_flag_drive_becomes_user() {
        for (text, want) in [
            ("/cygdrive/c/Users/Other/x", "/cygdrive/c/Users/<user>/x"),
            (
                r"\\wsl.localhost\Ubuntu\mnt\c\Users\Other\x",
                r"\\wsl.localhost\Ubuntu\mnt\c\Users\<user>\x",
            ),
            ("file:///c/Users/Other/x", "file:///c/Users/<user>/x"),
            ("nas:/c/Users/Other/x", "nas:/c/Users/<user>/x"),
            ("gcc -I/c/Users/Other/inc", "gcc -I/c/Users/<user>/inc"),
        ] {
            assert_eq!(scrub(text), want, "{text}");
        }
        assert_eq!(scrub("D:/x/users/maps/y"), "D:/x/users/maps/y");
    }

    #[test]
    fn a_profile_folders_short_name_is_replaced_too() {
        let identity = Identity {
            home_short: Some("USERPR~1".to_string()),
            ..Identity::from_profile(r"E:\UserProfiles\Jane")
        };
        assert_eq!(
            scrub_text(r"temp E:\USERPR~1\Jane\AppData\Local\Temp\x", &identity),
            r"temp %USERPROFILE%\AppData\Local\Temp\x"
        );
    }

    #[test]
    fn a_deeper_profiles_drive_stays_before_its_folder() {
        let identity = Identity::from_profile(r"E:\Corp\Profiles\Jane");
        assert_eq!(
            scrub_text(r"E:\Profiles\Jane\x", &identity),
            r"E:\%USERPROFILE%\x"
        );
        assert_eq!(
            scrub_text(r"E:\Corp\Profiles\Jane\x", &identity),
            r"%USERPROFILE%\x"
        );
    }

    #[test]
    fn a_multi_byte_character_right_before_a_driveless_path_does_not_panic() {
        assert_eq!(scrub(r"日\Users\Name\x"), r"日\%USERPROFILE%\x");
        assert_eq!(scrub("demos 😀/users/name/x"), "demos 😀/%USERPROFILE%/x");
        assert_eq!(
            scrub_text(
                r"日\Profiles\Jane\x",
                &Identity::from_profile(r"E:\Profiles\Jane")
            ),
            r"日\%USERPROFILE%\x"
        );
    }

    #[test]
    fn a_profile_right_on_a_drive_is_replaced_in_its_other_drive_forms() {
        let identity = Identity::from_profile(r"E:\Jane");
        for (text, want) in [
            ("E%3A%5CJane%5Cx", "%USERPROFILE%%5Cx"),
            ("/e/Jane/x", "/%USERPROFILE%/x"),
            ("/mnt/e/Jane/x", "/mnt/%USERPROFILE%/x"),
            (r"Temp\e--Jane-Repos-x", r"Temp\%USERPROFILE%-Repos-x"),
            (r"\\BOX\e$\Jane\x", r"\\BOX\%USERPROFILE%\x"),
            (r"E:\Jane\x", r"%USERPROFILE%\x"),
            (r"E:\Janet\x", r"E:\Janet\x"),
        ] {
            assert_eq!(scrub_text(text, &identity), want, "{text}");
        }
    }

    #[test]
    fn an_upper_cased_url_encoded_non_ascii_name_is_replaced() {
        let identity = Identity::from_profile(r"D:\Users\José");
        assert_eq!(
            scrub_text("GET /USERS/JOS%C3%89/x and /users/jos%c3%a9/y", &identity),
            "GET /%USERPROFILE%/x and /%USERPROFILE%/y"
        );
    }

    #[test]
    fn a_variable_or_a_bare_users_folder_is_kept() {
        let text = r"D:\Users\%USERNAME%\x and D:\Users\ and the users said hi";
        assert_eq!(scrub(text), text);
    }
}
