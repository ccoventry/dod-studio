//! Takes the Windows user name out of file names in a problem report's logs
//! (#2147): a spray picture `jane_star.png` or a take `match-jane-2` names
//! the account as much as its folder does, and [`super::scrub`] only looks at
//! folders.
//!
//! A user name is a word like any other, so where it stands decides:
//! - in a file's name, at the start or end of one of its words (`jane.png`,
//!   `myjane 2.dem`, `jane best shot.png`);
//! - as one of the parts of a joined name (`take_jane_3`), between folders
//!   (`demos/jane/a.dem`) and as a value (`name=jane`).
//!
//! As a word of its own (`killed Jane`) it stays: that is a player, whose
//! name is public in every demo and is kept so the log can be matched to it
//! (#934's decisions). So does a name that is everyone's ([`NAMES_NO_ONE`]).

use super::cut_paths::{FILE_EXTENSIONS, LINKING_WORDS};
use super::identity::{ENCODED_SEPARATORS, Identity, flattened, percent_encoded};
use super::scrub::{OTHER_USER_PLACEHOLDER, match_word};

/// User names that say nothing about who it is, and that the logs use as
/// words of their own: hiding one would only garble the log.
const NAMES_NO_ONE: [&str; 27] = [
    "admin",
    "administrator",
    "capture",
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
    "movie",
    "owner",
    "pc",
    "player",
    "profile",
    "steam",
    "studio",
    "test",
    "user",
    "windows",
];

/// Names that are a word of Studio's own sentences: before a file's name they
/// are that word more often (`Studio will open a.dem`).
const WORDS_OF_A_SENTENCE: [&str; 5] = ["chase", "grant", "mark", "may", "will"];

/// The shortest name hidden outside a file's name and a folder's: a shorter
/// one is part of a setting's name as often (`fps_max`).
const MIN_JOINED_LEN: usize = 4;

/// The shortest name hidden where more letters run on after or before it
/// (`janespray.png`): a shorter one starts too many other words.
const MIN_RUN_ON_LEN: usize = 4;

/// The most characters looked at on each side of a name for the word it
/// stands in: a file's name is no longer than that.
const MAX_WORD_LEN: usize = 260;

/// The most words of a file's name after the user name (`jane best shot.png`).
const MAX_WORDS_TO_A_FILE: usize = 4;

/// One way to write a user name.
struct Spelling {
    text: String,
    len: usize,
    in_a_sentence: bool,
}

/// `text` with the user name in it replaced by [`OTHER_USER_PLACEHOLDER`]
/// where it is part of a file's, a folder's or a joined name (see the
/// module's comment).
pub fn hide_in_names(text: &str, identity: &Identity) -> String {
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
            is_part_of_a_name(text, at, at + len, s).then_some(len)
        });
        if let Some(len) = found {
            out.push_str(&text[copied_to..at]);
            out.push_str(OTHER_USER_PLACEHOLDER);
            at += len;
            copied_to = at;
            continue;
        }
        at += text[at..].chars().next().map_or(1, char::len_utf8);
    }
    out.push_str(&text[copied_to..]);
    out
}

/// Every way a file's name can hold the profile folder's name, its short
/// form or the account's: as it is, URL-encoded, and with `-`, `_` or
/// nothing for a blank or a full stop. The longest first, so a short one
/// never leaves the rest of a longer one behind.
fn spellings(identity: &Identity) -> Vec<Spelling> {
    let names = identity
        .profile_name()
        .into_iter()
        .chain(identity.short_name.as_deref())
        .chain(identity.account_name.as_deref());
    let mut all: Vec<String> = Vec::new();
    for name in names {
        let joined = flattened(name);
        let forms = [
            Some(name.to_string()),
            percent_encoded(name),
            Some(joined.replace('-', "_")),
            Some(joined.replace('-', "")),
            Some(joined),
        ];
        for form in forms.into_iter().flatten() {
            let lower = form.to_lowercase();
            let identifies = form.chars().count() > 1
                && !NAMES_NO_ONE.contains(&lower.as_str())
                && !FILE_EXTENSIONS.contains(&lower.as_str());
            if identifies && !all.iter().any(|known| known.to_lowercase() == lower) {
                all.push(form);
            }
        }
    }
    all.sort_by_key(|form| std::cmp::Reverse(form.len()));
    all.into_iter()
        .map(|text| Spelling {
            len: text.chars().count(),
            in_a_sentence: WORDS_OF_A_SENTENCE.contains(&text.to_lowercase().as_str()),
            text,
        })
        .collect()
}

/// Whether the user name `spelling` at `start..end` of `text` is part of a
/// file's, a folder's or a joined name, and not a word of its own or the
/// middle of another word.
fn is_part_of_a_name(text: &str, start: usize, end: usize, spelling: &Spelling) -> bool {
    let (before, after) = (&text[..start], &text[end..]);
    let name = &text[start..end];
    let starts = starts_a_part(before, name);
    let ends = ends_a_part(name, after);
    if !starts && !ends {
        return false;
    }
    let word_before = word_start(before);
    let word_after = word_end(after);
    let names_a_file = ends_with_a_file(word_after);
    if !(starts && ends) {
        return names_a_file && spelling.len >= MIN_RUN_ON_LEN;
    }
    if names_a_file || is_a_folder_or_a_value(before, after) {
        return true;
    }
    if spelling.len < MIN_JOINED_LEN {
        return false;
    }
    if joins_other_parts(word_before) || joins_other_parts(word_after) {
        return true;
    }
    !spelling.in_a_sentence && leads_to_a_file(&after[word_after.len()..])
}

/// Whether a part of a name can start after `before`: after anything but a
/// letter, after a URL-encoded separator, or at a capital after a small
/// letter (`myJane`).
fn starts_a_part(before: &str, name: &str) -> bool {
    let Some(last) = before.chars().next_back() else {
        return true;
    };
    let after_encoded = before.len() >= 3
        && before
            .get(before.len() - 3..)
            .is_some_and(|t| ENCODED_SEPARATORS.iter().any(|e| t.eq_ignore_ascii_case(e)));
    !last.is_alphabetic()
        || after_encoded
        || (last.is_lowercase() && name.starts_with(char::is_uppercase))
}

/// Whether a part of a name can end before `after`: before anything but a
/// letter, or at a capital after a small letter (`JaneSpray`).
fn ends_a_part(name: &str, after: &str) -> bool {
    after.chars().next().is_none_or(|next| {
        !next.is_alphabetic() || (next.is_uppercase() && name.ends_with(char::is_lowercase))
    })
}

/// Whether `c` can be inside one word of a file's name. A `=` or a bracket
/// can too, but in a log it is what stands around the name more often.
fn is_in_a_word(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(
            c,
            '_' | '-' | '.' | '~' | '%' | '+' | '$' | '#' | '&' | '!' | '@'
        )
}

/// The part of the word before `before`'s end.
fn word_start(before: &str) -> &str {
    let len: usize = before
        .chars()
        .rev()
        .take(MAX_WORD_LEN)
        .take_while(|&c| is_in_a_word(c))
        .map(char::len_utf8)
        .sum();
    &before[before.len() - len..]
}

/// The part of the word after `after`'s start.
fn word_end(after: &str) -> &str {
    let len: usize = after
        .chars()
        .take(MAX_WORD_LEN)
        .take_while(|&c| is_in_a_word(c))
        .map(char::len_utf8)
        .sum();
    &after[..len]
}

/// Whether a word, or the rest of one, ends with a known kind of file
/// (`_star.png`, also before a sentence's full stop).
fn ends_with_a_file(rest: &str) -> bool {
    let rest = rest.trim_end_matches('.');
    rest.rsplit_once('.').is_some_and(|(_, extension)| {
        FILE_EXTENSIONS
            .iter()
            .any(|known| known.eq_ignore_ascii_case(extension))
    })
}

/// Whether the user name stands next to a path's separator, or is a value
/// (`name=jane`).
fn is_a_folder_or_a_value(before: &str, after: &str) -> bool {
    let is_a_value = before
        .strip_suffix('=')
        .is_some_and(|setting| setting.ends_with(char::is_alphanumeric));
    is_a_value || before.ends_with(['\\', '/']) || after.starts_with(['\\', '/'])
}

/// Whether the rest of a word joins the user name to another part, a letter
/// or a digit: `take_` and `2`, but not the `-` of `-jane-` or a full stop.
fn joins_other_parts(rest: &str) -> bool {
    rest.contains(char::is_alphanumeric)
}

/// Whether the words after the user name are the rest of a file's name
/// (` best shot.png`).
fn leads_to_a_file(after: &str) -> bool {
    let mut rest = after;
    for _ in 0..MAX_WORDS_TO_A_FILE {
        let Some(next) = rest.strip_prefix(' ') else {
            return false;
        };
        let word = word_end(next);
        if !word.contains(char::is_alphanumeric)
            || LINKING_WORDS.iter().any(|w| w.eq_ignore_ascii_case(word))
        {
            return false;
        }
        if ends_with_a_file(word) {
            return true;
        }
        rest = &next[word.len()..];
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hide(text: &str) -> String {
        hide_in_names(text, &Identity::from_profile(r"D:\Users\Jane"))
    }

    fn hide_for(name: &str, text: &str) -> String {
        hide_in_names(text, &Identity::from_profile(&format!(r"D:\Users\{name}")))
    }

    #[test]
    fn a_spray_picture_named_after_the_user_loses_the_name() {
        for (text, want) in [
            (
                "spray: built jane_star.png: 64x64, key 0a1b",
                "spray: built <user>_star.png: 64x64, key 0a1b",
            ),
            (
                "spray: Jane2.png not used -- it is not a PNG",
                "spray: <user>2.png not used -- it is not a PNG",
            ),
            (
                "spray: TE_PLAYERDECAL for m00cat (slot 3, STEAM_0:1:2) -> JANE.png",
                "spray: TE_PLAYERDECAL for m00cat (slot 3, STEAM_0:1:2) -> <user>.png",
            ),
            ("built janespray.png: 1x1", "built <user>spray.png: 1x1"),
            ("built myjane.png: 1x1", "built my<user>.png: 1x1"),
            ("built myJaneSpray.png", "built my<user>Spray.png"),
            ("built old-jane.v2.png.", "built old-<user>.v2.png."),
            (
                "built jane best shot.png: 1x1",
                "built <user> best shot.png: 1x1",
            ),
            ("built best jane.png: 1x1", "built best <user>.png: 1x1"),
        ] {
            assert_eq!(hide(text), want, "{text}");
        }
    }

    #[test]
    fn a_joined_name_a_folder_and_a_value_lose_the_name() {
        for (text, want) in [
            (
                "base_name=match_jane_b1 clip_type=pov",
                "base_name=match_<user>_b1 clip_type=pov",
            ),
            (
                "base_name=jane clip_type=pov",
                "base_name=<user> clip_type=pov",
            ),
            ("session jane-2026 is ready", "session <user>-2026 is ready"),
            (r"D:\Videos\Jane\a.mp4", r"D:\Videos\<user>\a.mp4"),
            ("viewdemo \"demos/jane\"", "viewdemo \"demos/<user>\""),
            ("GET /x%5CJane%5Ca", "GET /x%5C<user>%5Ca"),
        ] {
            assert_eq!(hide(text), want, "{text}");
        }
    }

    #[test]
    fn a_player_and_a_longer_word_keep_the_name() {
        for text in [
            "m00cat (STEAM_0:1:6155141) killed Jane",
            "Jane: hi, -=Jane=- and [TAG]Jane were in scrim.dem",
            "Jane in scrim.dem",
            "janet_spray and dejaneiro",
            "dod_janeiro is loaded",
        ] {
            assert_eq!(hide(text), text);
        }
    }

    #[test]
    fn a_name_that_is_everyones_or_a_kind_of_file_stays() {
        for name in ["User", "Admin", "dod", "Demo", "png"] {
            let text = r"dod_anzio.bsp user.png D:\demo\admin.dem demo_1 a.png";
            assert_eq!(hide_for(name, text), text, "{name}");
        }
        let text = "a b.dem x_a.png";
        assert_eq!(hide_for("a", text), text);
    }

    #[test]
    fn a_short_name_goes_from_files_only() {
        assert_eq!(
            hide_for("max", "fps_max 100, max.png, maximum.png, max_2.dem"),
            "fps_max 100, <user>.png, maximum.png, <user>_2.dem"
        );
    }

    #[test]
    fn a_word_of_a_sentence_before_a_file_stays() {
        assert_eq!(
            hide_for("Will", "Studio will open a.dem, not will_1.dem"),
            "Studio will open a.dem, not <user>_1.dem"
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
            assert_eq!(hide_in_names(text, &identity), want, "{text}");
        }
    }

    #[test]
    fn a_name_with_letters_outside_ascii_goes_in_any_case() {
        assert_eq!(hide_for("josé", "JOSÉ_1.png日"), "<user>_1.png日");
        assert_eq!(hide_for("josé", "日JOSÉ.png"), "日<user>.png");
    }
}
