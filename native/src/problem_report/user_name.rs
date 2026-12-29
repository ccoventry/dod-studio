//! Takes the Windows user name out of a problem report's logs wherever it
//! stands as a word or as a part of a name (#2147). [`super::scrub`] takes it
//! out of the profile's folder; a spray picture `jane (2).png`, a take
//! `match-jane-2` or a demo the game names `jane vs bob` gives the account
//! away as much, and a log doesn't say where such a name begins.
//!
//! A player with the same name goes too: a log can't tell the two apart, and
//! the map, the time and the SteamID still match the line to its demo. Every
//! other player's name stays (#934's decisions).
//!
//! What stays:
//! - a name that is everyone's ([`NAMES_NO_ONE`]);
//! - one that the logs use as a word of their own ([`is_ordinary`]), but for
//!   where it is a file's or a folder's: in a word with a file's ending, next
//!   to a path's separator, or before a copy's ` (2)`;
//! - a name with letters run on to it (`janet`), but for a file's name, where
//!   it goes from the start or the end (`janespray.png`);
//! - a map's (`dod_charlie`), a setting's or a weapon's (`cl_bob`,
//!   `weapon_colt`), and the logs' own phrases ([`OWN_PHRASES`]).

use super::cut_paths::FILE_EXTENSIONS;
use super::identity::{Identity, flattened, percent_encoded};
use super::scrub::{OTHER_USER_PLACEHOLDER, ends_with_encoded_separator, match_word};

/// User names that say nothing about who it is, and that the logs use as
/// words of their own: hiding one would only garble the log.
const NAMES_NO_ONE: [&str; 34] = [
    "admin",
    "administrator",
    "capture",
    "default",
    "demo",
    "demos",
    "desktop",
    "dod",
    "dodstudio",
    "game",
    "gamer",
    "games",
    "half-life",
    "hidden",
    "hl",
    "hlae",
    "home",
    "laptop",
    "local",
    "main",
    "movie",
    "network",
    "owner",
    "pc",
    "player",
    "profile",
    "public",
    "steam",
    "studio",
    "system",
    "test",
    "user",
    "video",
    "windows",
];

/// Names that the logs' sentences, dates and settings hold as words
/// (`Studio will open a.dem`, `fps_max 100`): replacing those would say what
/// the name is.
const WORDS_OF_THE_LOGS: [&str; 11] = [
    "can", "chase", "grant", "jan", "mark", "max", "may", "miles", "min", "rate", "will",
];

/// What stands right before and after a name in the logs' own phrases, where
/// it is no user's (`x-ray`, `the death cam`, `joe_dirt/bowl.wav`).
const OWN_PHRASES: [(&str, &str, &str); 4] = [
    ("bob", "live ", ""),
    ("cam", "death ", ""),
    ("joe", "", "_dirt"),
    ("ray", "x-", ""),
];

/// What the game's settings and weapons and the hook's commands start with:
/// a name later in such a word is part of it (`cl_bob`, `weapon_colt`).
const GAME_PREFIXES: [&str; 10] = [
    "ammo_", "cl_", "ds_", "fps_", "gl_", "hud_", "mirv_", "mp_", "sv_", "weapon_",
];

/// The kinds of file the game keeps under a map's name.
const MAP_FILES: [&str; 7] = ["bmp", "bsp", "cfg", "res", "tga", "txt", "wad"];

/// Stands for the user name until every pass has run. The cut of the folder
/// paths would read the `<` of [`OTHER_USER_PLACEHOLDER`] as the end of a
/// path, so this is a word like any other.
const STAND_IN: &str = "DodStudioHidUserName";

/// The shortest name hidden wherever it stands.
const MIN_LEN_ANYWHERE: usize = 3;

/// The shortest name hidden where letters run on after or before it
/// (`janespray.png`): a shorter one starts too many other words.
const MIN_RUN_ON_LEN: usize = 4;

/// What a map's name starts with.
const MAP_PREFIX: &str = "dod_";

/// The most characters looked at on each side of a name for the word it
/// stands in: a file's name is no longer than that.
pub(super) const MAX_WORD_LEN: usize = 260;

/// One way to write a user name.
pub(super) struct Spelling {
    pub(super) text: String,
    len: usize,
    is_ordinary: bool,
}

/// `text` with the user name in it replaced by [`OTHER_USER_PLACEHOLDER`]
/// (see the module's comment). `cut` shortens the folder paths in between:
/// a folder is known by the separators around it, which the cut removes.
pub fn hide_user_name(
    text: &str,
    identity: &Identity,
    cut: impl FnOnce(String) -> String,
) -> String {
    cut(mark_user_name(text, identity)).replace(STAND_IN, OTHER_USER_PLACEHOLDER)
}

/// `text` with the user name in it replaced by [`STAND_IN`].
fn mark_user_name(text: &str, identity: &Identity) -> String {
    let spellings = spellings(identity);
    if spellings.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut copied_to = 0;
    let mut at = 0;
    while at < text.len() {
        let found = spellings.iter().find_map(|s| {
            let len = match_word(&text[at..], &s.text)?;
            is_the_user_name(text, at, at + len, s).then_some(len)
        });
        if let Some(len) = found {
            out.push_str(&text[copied_to..at]);
            out.push_str(STAND_IN);
            at += len;
            copied_to = at;
            continue;
        }
        at += text[at..].chars().next().map_or(1, char::len_utf8);
    }
    out.push_str(&text[copied_to..]);
    out
}

/// Every way a log can hold the profile folder's name, its short form or the
/// account's: as it is, URL-encoded, and with `-`, `_` or nothing for a blank
/// or a full stop. The longest first, so a short one never leaves the rest of
/// a longer one behind.
pub(super) fn spellings(identity: &Identity) -> Vec<Spelling> {
    let names = identity
        .profile_name()
        .into_iter()
        .chain(identity.short_name.as_deref())
        .chain(identity.account_name.as_deref());
    let mut all: Vec<Spelling> = Vec::new();
    for name in names {
        let joined = flattened(name);
        let forms = [
            Some(name.to_string()),
            percent_encoded(name),
            Some(joined.replace('-', "_")),
            Some(joined.replace('-', "")),
            Some(joined),
        ];
        for text in forms.into_iter().flatten() {
            let lower = text.to_lowercase();
            let len = text.chars().count();
            let identifies = len > 1
                && text.contains(char::is_alphanumeric)
                && !NAMES_NO_ONE.contains(&lower.as_str())
                && !FILE_EXTENSIONS.contains(&lower.as_str());
            if identifies && !all.iter().any(|known| known.text.to_lowercase() == lower) {
                all.push(Spelling {
                    len,
                    is_ordinary: is_ordinary(&lower, len),
                    text,
                });
            }
        }
    }
    all.sort_by_key(|spelling| std::cmp::Reverse(spelling.text.len()));
    all
}

/// Whether the logs hold the word `lower` where no user is meant, so it is
/// hidden in a file's name only: one of [`WORDS_OF_THE_LOGS`], two letters, a
/// number (a SteamID, a time), or a word that a hash can hold (`abe`).
fn is_ordinary(lower: &str, len: usize) -> bool {
    len < MIN_LEN_ANYWHERE
        || WORDS_OF_THE_LOGS.contains(&lower)
        || lower.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether the text at `start..end`, spelled like the user name, is it and
/// not a part of another word, a word of the log's own or a map.
pub(super) fn is_the_user_name(text: &str, start: usize, end: usize, spelling: &Spelling) -> bool {
    let (before, name, after) = (&text[..start], &text[start..end], &text[end..]);
    let starts = starts_a_part(before, name);
    let ends = ends_a_part(name, after);
    if !starts && !ends {
        return false;
    }
    let rest_of_word = word_end(after);
    let extension = file_extension(rest_of_word);
    if !(starts && ends) {
        return extension.is_some() && !spelling.is_ordinary && spelling.len >= MIN_RUN_ON_LEN;
    }
    if is_the_logs_own(before, name, after, extension) {
        return false;
    }
    !spelling.is_ordinary
        || extension.is_some()
        || is_a_folder(before, name, after)
        || names_a_copy(after)
}

/// Whether the name is part of a map's, a setting's or a weapon's name, or of
/// one of the logs' own phrases or words (`won't`). `extension` is the one
/// its word ends with.
fn is_the_logs_own(before: &str, name: &str, after: &str, extension: Option<&str>) -> bool {
    let is_one_of = |list: &[&str], text: &str| list.iter().any(|e| e.eq_ignore_ascii_case(text));
    if names_a_map(before) && extension.is_none_or(|e| is_one_of(&MAP_FILES, e)) {
        return true;
    }
    if extension.is_none() && starts_like_the_games(word_start(before)) {
        return true;
    }
    let is_a_negation = after
        .strip_prefix("'t")
        .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric));
    is_a_negation
        || OWN_PHRASES.iter().any(|(own, start, end)| {
            own.eq_ignore_ascii_case(name) && before.ends_with(start) && after.starts_with(end)
        })
}

/// Whether a word that starts with `start` is one of the game's
/// ([`GAME_PREFIXES`]).
fn starts_like_the_games(start: &str) -> bool {
    GAME_PREFIXES.iter().any(|prefix| {
        start
            .get(..prefix.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
    })
}

/// Whether the name is next to a path's separator. A `/` stands between other
/// words too: after one in `min/max`, or after a number in `40 MB/s` and
/// `3/40`, it is no path's.
fn is_a_folder(before: &str, name: &str, after: &str) -> bool {
    if before.ends_with('\\') || after.starts_with('\\') || ends_with_encoded_separator(before) {
        return true;
    }
    let leads = after.starts_with('/');
    let follows = before.strip_suffix('/').is_some_and(|parent| {
        let path = word_start(parent);
        let is_in_a_known_path =
            path.contains(":/") || path.ends_with(':') || path.contains("..") || path.contains('%');
        // What tells `demos/40` from `3/40` is the word before the `/`.
        let is_a_whole_word = path.contains(char::is_alphabetic)
            || (name.chars().count() >= MIN_LEN_ANYWHERE && name.contains(char::is_alphabetic));
        let is_a_pair = WORDS_OF_THE_LOGS
            .iter()
            .any(|word| word.eq_ignore_ascii_case(path));
        leads || is_in_a_known_path || (is_a_whole_word && !is_a_pair)
    });
    follows || (leads && file_extension(path_end(after)).is_some())
}

/// Whether what follows the name is how Windows or a browser names a copy
/// (`jane (2).png`, `jane(2).png`, `jane - Copy.png`).
fn names_a_copy(after: &str) -> bool {
    let is_numbered = after
        .trim_start_matches(' ')
        .strip_prefix('(')
        .and_then(|rest| rest.split_once(')'))
        .is_some_and(|(number, _)| {
            !number.is_empty() && number.len() <= 3 && number.bytes().all(|b| b.is_ascii_digit())
        });
    is_numbered || after.starts_with(" - Copy")
}

/// Whether `before` ends with a map's prefix that starts its word.
fn names_a_map(before: &str) -> bool {
    let prefix_at = before.len().checked_sub(MAP_PREFIX.len());
    prefix_at.is_some_and(|at| {
        before
            .get(at..)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(MAP_PREFIX))
            && !before[..at].ends_with(char::is_alphanumeric)
    })
}

/// Whether a part of a name can start after `before`: after anything but a
/// letter (or, before a digit, another digit), after a URL-encoded separator,
/// or at a capital after a small letter (`myJane`).
fn starts_a_part(before: &str, name: &str) -> bool {
    let Some(last) = before.chars().next_back() else {
        return true;
    };
    if last.is_numeric() && name.starts_with(char::is_numeric) {
        return false;
    }
    !last.is_alphabetic()
        || ends_with_encoded_separator(before)
        || (last.is_lowercase() && name.starts_with(char::is_uppercase))
}

/// Whether a part of a name can end before `after`: before anything but a
/// letter (or, after a digit, another digit), or at a capital after a small
/// letter (`JaneSpray`).
fn ends_a_part(name: &str, after: &str) -> bool {
    after.chars().next().is_none_or(|next| {
        if next.is_numeric() && name.ends_with(char::is_numeric) {
            return false;
        }
        !next.is_alphabetic() || (next.is_uppercase() && name.ends_with(char::is_lowercase))
    })
}

/// Whether `c` can be inside a word of a file's name. A bracket or a comma
/// can too, but in a log it stands around the name more often.
fn is_in_a_word(c: char) -> bool {
    c.is_alphanumeric() || "_-.~%+$#&!@".contains(c)
}

fn is_in_a_path(c: char) -> bool {
    is_in_a_word(c) || matches!(c, '/' | '\\' | ':')
}

/// The rest of the word that `after` goes on with.
fn word_end(after: &str) -> &str {
    lead_of(after, is_in_a_word)
}

/// The rest of the path without blanks that `after` goes on with.
fn path_end(after: &str) -> &str {
    lead_of(after, is_in_a_path)
}

/// The characters `text` starts with that `belongs` takes.
fn lead_of(text: &str, belongs: fn(char) -> bool) -> &str {
    let len: usize = text
        .chars()
        .take(MAX_WORD_LEN)
        .take_while(|&c| belongs(c))
        .map(char::len_utf8)
        .sum();
    &text[..len]
}

/// The start of the word or the path without blanks that `before` ends in.
fn word_start(before: &str) -> &str {
    let len: usize = before
        .chars()
        .rev()
        .take(MAX_WORD_LEN)
        .take_while(|&c| is_in_a_path(c))
        .map(char::len_utf8)
        .sum();
    &before[before.len() - len..]
}

/// The known kind of file the rest of a word ends with (`png` in
/// `_star.png`), also before a sentence's full stop.
fn file_extension(rest_of_word: &str) -> Option<&str> {
    let (_, extension) = rest_of_word.trim_end_matches('.').rsplit_once('.')?;
    FILE_EXTENSIONS
        .iter()
        .any(|known| known.eq_ignore_ascii_case(extension))
        .then_some(extension)
}

#[cfg(test)]
mod tests {
    use super::super::cut_paths::cut_folder_paths;
    use super::*;

    fn hide(text: &str) -> String {
        hide_for("Jane", text)
    }

    fn hide_for(name: &str, text: &str) -> String {
        hide_user_name(
            text,
            &Identity::from_profile(&format!(r"D:\Users\{name}")),
            |text| text,
        )
    }

    #[test]
    fn a_picture_named_after_the_user_loses_the_name() {
        for (text, want) in [
            (
                "built jane_star.png: 64x64, key 0a1b",
                "built <user>_star.png: 64x64, key 0a1b",
            ),
            (
                "Jane2.png not used -- not a PNG",
                "<user>2.png not used -- not a PNG",
            ),
            (
                "(slot 3, STEAM_0:1:2) -> JANE.png",
                "(slot 3, STEAM_0:1:2) -> <user>.png",
            ),
            ("built janespray.png: 1x1", "built <user>spray.png: 1x1"),
            ("built myjane.png: 1x1", "built my<user>.png: 1x1"),
            ("built myJaneSpray.png", "built my<user>Spray.png"),
            ("built old-jane.v2.png.", "built old-<user>.v2.png."),
            ("built jane (2).png: 1x1", "built <user> (2).png: 1x1"),
            ("built jane(2).png: 1x1", "built <user>(2).png: 1x1"),
            ("built jane - Copy.png: 1x1", "built <user> - Copy.png: 1x1"),
            ("built jane's spray.png", "built <user>'s spray.png"),
            ("built [jane], red.png", "built [<user>], red.png"),
            (
                "built jane on a very big red tank.png",
                "built <user> on a very big red tank.png",
            ),
        ] {
            assert_eq!(hide(text), want, "{text}");
        }
    }

    #[test]
    fn a_demo_a_folder_and_a_value_lose_the_name() {
        for (text, want) in [
            (
                "base_name=match_jane_b1 clip_type=pov",
                "base_name=match_<user>_b1 clip_type=pov",
            ),
            (
                "base_name=jane clip_type=pov",
                "base_name=<user> clip_type=pov",
            ),
            (r"D:\my jane demos\a.mp4", r"D:\my <user> demos\a.mp4"),
            (
                "viewdemo \"demos/jane vs bob\"",
                "viewdemo \"demos/<user> vs bob\"",
            ),
            (
                "viewdemo jane: never started",
                "viewdemo <user>: never started",
            ),
            ("GET /x%5CJane%5Ca", "GET /x%5C<user>%5Ca"),
        ] {
            assert_eq!(hide(text), want, "{text}");
        }
    }

    #[test]
    fn a_player_with_the_users_name_goes_and_others_stay() {
        assert_eq!(
            hide("m00cat (STEAM_0:1:6155141) killed Jane, Janet and -=Jane=-"),
            "m00cat (STEAM_0:1:6155141) killed <user>, Janet and -=<user>=-"
        );
        for text in ["janet_spray and dejaneiro", "dod_janeiro is loaded"] {
            assert_eq!(hide(text), text);
        }
    }

    #[test]
    fn a_name_that_is_everyones_or_a_kind_of_file_stays() {
        let text = r"dod_anzio.bsp user.png D:\demo\admin.dem demo_1 a.png x_a.png";
        for name in ["User", "Admin", "dod", "Demo", "png", "a", "-"] {
            assert_eq!(hide_for(name, text), text, "{name}");
        }
    }

    #[test]
    fn a_word_of_the_logs_goes_from_files_and_folders_only() {
        for (name, text, want) in [
            (
                "max",
                r"fps_max 100, max.png, maximum.png, D:\max\a.dem",
                r"fps_max 100, <user>.png, maximum.png, D:\<user>\a.dem",
            ),
            (
                "Will",
                "Studio will open a.dem, not will_1.dem",
                "Studio will open a.dem, not <user>_1.dem",
            ),
            (
                "mb",
                "40 MB/s, 40 MB (12 files), mb.png",
                "40 MB/s, 40 MB (12 files), <user>.png",
            ),
            ("max", "min/max, max/min", "min/max, max/min"),
            (
                "40",
                "3/40 done, %USERPROFILE%/40, `demos/40`",
                "3/40 done, %USERPROFILE%/<user>, `demos/<user>`",
            ),
            (
                "jo",
                "demos/jo vs bob opens `D:/My Videos/jo`",
                "demos/<user> vs bob opens `D:/My Videos/<user>`",
            ),
            ("abe", "key 0abe12, abe.png", "key 0abe12, <user>.png"),
            (
                "1234",
                "STEAM_0:1:1234 0.1234 s, 91234.dem, 1234.dem",
                "STEAM_0:1:1234 0.1234 s, 91234.dem, <user>.dem",
            ),
        ] {
            assert_eq!(hide_for(name, text), want, "{text}");
        }
    }

    #[test]
    fn a_word_of_the_logs_goes_from_a_folder_before_the_cut_takes_its_separators() {
        for (text, kept, sent) in [
            (
                r"Folder `D:\Videos\max` is not a folder",
                r"Folder `D:\Videos\<user>` is not a folder",
                "Folder `<user>` is not a folder",
            ),
            (
                r"Take folder `D:\Videos\max clips` saved",
                r"Take folder `D:\Videos\<user> clips` saved",
                "Take folder `<user> clips` saved",
            ),
            (
                "Saved D:/max/a.mp4, demos/max/a.dem, max/a.dem to D:/max",
                "Saved D:/<user>/a.mp4, demos/<user>/a.dem, <user>/a.dem to D:/<user>",
                "Saved a.mp4, a.dem, a.dem to <user>",
            ),
            (
                "built max (2).png, max(2).png, max - Copy.png, x%5Cmax%5Cy",
                "built <user> (2).png, <user>(2).png, <user> - Copy.png, x%5C<user>%5Cy",
                "built <user> (2).png, <user>(2).png, <user> - Copy.png, x%5C<user>%5Cy",
            ),
            (
                "demo_locate: demos/max vs bob opens x",
                "demo_locate: demos/<user> vs bob opens x",
                "demo_locate: <user> vs bob opens x",
            ),
            (
                "Folder `D:/My Videos/max` is not a folder",
                "Folder `D:/My Videos/<user>` is not a folder",
                "Folder `<user>` is not a folder",
            ),
        ] {
            assert_eq!(hide_for("max", text), kept, "{text}");
            let identity = Identity::from_profile(r"D:\Users\max");
            let cut = |text: String| cut_folder_paths(&text);
            assert_eq!(hide_user_name(text, &identity, cut), sent, "{text}");
        }
    }

    #[test]
    fn the_logs_own_phrases_and_the_games_names_stay() {
        for (name, text) in [
            ("Don", "the clips don't all fit"),
            ("Won", "these demos won't play"),
            ("Bob", "cl_bob 0, ds_view_follow_cl_bob 1, live bob 7"),
            ("Ray", "x-ray: slot 7 not installed"),
            ("Cam", "player 7's death cam is over"),
            ("Joe", "joe_dirt/bowl.wav"),
            ("Colt", "weapon_colt, ammo_colt"),
            ("Min", "no progress for 7 min"),
        ] {
            assert_eq!(hide_for(name, text), text);
        }
        assert_eq!(hide_for("Don", "don killed Don"), "<user> killed <user>");
    }

    #[test]
    fn a_map_keeps_its_name() {
        assert_eq!(
            hide_for(
                "Charlie",
                "dod_charlie, dod/maps/dod_charlie.bsp, dod_charlie.cfg, dod_charlie.dem"
            ),
            "dod_charlie, dod/maps/dod_charlie.bsp, dod_charlie.cfg, dod_<user>.dem"
        );
    }

    #[test]
    fn every_spelling_of_the_name_goes() {
        let identity = Identity {
            short_name: Some("JANESO~1".to_string()),
            account_name: Some("jsomeone".to_string()),
            ..Identity::from_profile(r"D:\Users\Jane Someone")
        };
        for (text, want) in [
            ("jane someone.png", "<user>.png"),
            ("jane_someone_2.png", "<user>_2.png"),
            ("jane-someone.png", "<user>.png"),
            ("janesomeone.png", "<user>.png"),
            ("Jane%20Someone.png", "<user>.png"),
            ("JANESO~1.PNG", "<user>.PNG"),
            ("x_jsomeone.dem", "x_<user>.dem"),
        ] {
            assert_eq!(hide_user_name(text, &identity, |text| text), want, "{text}");
        }
    }

    #[test]
    fn a_name_with_letters_outside_ascii_goes_in_any_case() {
        assert_eq!(hide_for("josé", "JOSÉ_1.png日"), "<user>_1.png日");
        assert_eq!(hide_for("josé", "日JOSÉ.png"), "日<user>.png");
    }
}
