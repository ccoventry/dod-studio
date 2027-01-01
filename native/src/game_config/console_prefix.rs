//! The hook DLL's console prefix, and the names it had before #555.
//!
//! #555 renamed every `dodstudio_*` cvar and command the hook registers: the
//! prefix became `ds_` and the area a name belongs to comes second
//! (`dodstudio_hide_scoreboard` is `ds_hud_hide_scoreboard`). The old -> new
//! table is the hook's own `old_names.rs`, compiled in here as a module so
//! both sides read one list. The game gets no aliases for these, so an old
//! name typed in the console, or left in a config, does nothing. What the app
//! can do about that lives here:
//!
//! - Studio's own settings move to the new names when they load
//!   (`settings_manager`), since that file is the app's.
//! - The game's `.cfg` files are the user's and are never written:
//!   `cfg_scan` reports a line that still uses an old name, and which name
//!   replaces it.
//!
//! A few `ds_` names were renamed since (`ds_view_use_cl_bob`, #1847); they
//! sit at the end of the same table and move the same way. Unlike the
//! `dodstudio_` ones they still work in the game, as deprecated names that
//! set the new one and say so, except those in `MEANING_CHANGED`, which
//! only print the new name and set nothing
//! (`goldsrc-hooks/src/old_name_notice.rs`, #1857, #1877). `cfg_scan` still
//! reports them, so a config moves off a deprecated name, and reads a value
//! one sets as the new name's ([`passed_on_to`]).

/// The prefix of every console name the hook registers (`goldsrc-hooks`'
/// `names.rs`).
pub const PREFIX: &str = "ds_";

/// The prefix before #555.
pub const OLD_PREFIX: &str = "dodstudio_";

#[path = "../../../goldsrc-hooks/src/old_names.rs"]
mod old_names;
use old_names::MEANING_CHANGED;
pub use old_names::OLD_NAMES;

/// The new name a renamed `ds_` name sets in the game (#1877), or `None`
/// for any other word: a `dodstudio_` name (it does nothing), a row in
/// `MEANING_CHANGED` (it sets nothing), or a name that was never renamed.
/// Case does not matter, as it does not to the console. `cfg_scan` pools a
/// value under the name it sets, so an old and a new spelling of one setting
/// are seen to conflict. The command tiers still match names as spelled: a
/// passed-on new name in a tier list would need them to go through this too
/// (`cfg_scan_tests`' `no_passed_on_name_is_in_a_command_tier` checks none is).
pub fn passed_on_to(word: &str) -> Option<&'static str> {
    OLD_NAMES
        .iter()
        .find(|(old, _)| {
            old.starts_with(PREFIX)
                && old.eq_ignore_ascii_case(word)
                && !MEANING_CHANGED.iter().any(|m| m.eq_ignore_ascii_case(old))
        })
        .map(|(_, new)| *new)
}

/// The name that replaced a renamed one, #555's or a `ds_` one since
/// (`dodstudio_hide_scoreboard` gives `ds_hud_hide_scoreboard`,
/// `ds_view_use_cl_bob` gives `ds_view_follow_cl_bob`), or `None` for any
/// other word. Case does not matter, as it does not to the console; a folder
/// or file that shares the old prefix (`dodstudio_hd`, `dodstudio_helper`)
/// is no console name and gives
/// `None`.
pub fn current_name(word: &str) -> Option<String> {
    OLD_NAMES
        .iter()
        .find(|(old, _)| old.eq_ignore_ascii_case(word))
        .map(|(_, new)| (*new).to_string())
}

/// Each word of `text` (a run of letters, digits and `_`) with its byte range.
fn words(text: &str) -> Vec<(usize, &str)> {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut start = None;
    let mut out = Vec::new();
    for (i, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        match (start, is_word(c)) {
            (None, true) => start = Some(i),
            (Some(s), false) => {
                out.push((s, &text[s..i]));
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// Every renamed name in `text`, as (the old name as written, its current
/// name), first use first and each once. A whole word only, so a bind's or
/// an alias's quoted payload counts too: it fails just the same when the key
/// is pressed.
pub fn old_names_in(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (_, word) in words(text) {
        if let Some(new) = current_name(word)
            && !out.iter().any(|(old, _)| old == word)
        {
            out.push((word.to_string(), new));
        }
    }
    out
}

/// `command` with every renamed name swapped for its current one, or `None`
/// when it has none. Only whole words the hook registered change, so a path
/// such as `dodstudio_hd/world` is left as it is.
pub fn migrated(command: &str) -> Option<String> {
    let mut out = String::with_capacity(command.len());
    let mut copied = 0;
    for (start, word) in words(command) {
        if let Some(new) = current_name(word) {
            out.push_str(&command[copied..start]);
            out.push_str(&new);
            copied = start + word.len();
        }
    }
    (copied > 0).then(|| {
        out.push_str(&command[copied..]);
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_old_name_becomes_the_name_in_the_table() {
        assert_eq!(
            current_name("dodstudio_hide_scoreboard").as_deref(),
            Some("ds_hud_hide_scoreboard")
        );
        assert_eq!(
            current_name("DodStudio_Seek_To").as_deref(),
            Some("ds_demo_seek_to")
        );
        assert_eq!(
            current_name("dodstudio_pov_live_bob").as_deref(),
            Some("ds_view_follow_cl_bob")
        );
        // Not console names: folders, files, the bare prefix, unknown names,
        // names already moved.
        for word in [
            "dodstudio_hd",
            "dodstudio_ui",
            "dodstudio_helper",
            "dodstudio_primer",
            "dodstudio_chain_01",
            "dodstudio_",
            "dodstudio_hide_sprite",
            "ds_hide_scoreboard",
            "ds_hud_hide_scoreboard",
            "hide_scoreboard",
            "",
        ] {
            assert_eq!(current_name(word), None, "{word}");
        }
    }

    #[test]
    fn old_names_are_found_as_whole_words_anywhere_on_a_line() {
        assert_eq!(
            old_names_in(
                "bind F7 \"dodstudio_clear_decals; dodstudio_seek_by -10\"; dodstudio_clear_decals"
            ),
            vec![
                (
                    "dodstudio_clear_decals".to_string(),
                    "ds_map_clear_decals".to_string()
                ),
                (
                    "dodstudio_seek_by".to_string(),
                    "ds_demo_seek_by".to_string()
                ),
            ]
        );
        assert!(old_names_in("exec dodstudio_helper.cfg").is_empty());
        assert!(old_names_in("ds_hud_hide_scoreboard 1").is_empty());
        // A `ds_` name renamed since #555 (#1819).
        assert_eq!(
            old_names_in("ds_hud_hide_hints 1"),
            vec![(
                "ds_hud_hide_hints".to_string(),
                "ds_hud_hide_mg_hint".to_string()
            )]
        );
        // A `ds_` name renamed since #555 (#1847).
        assert_eq!(
            old_names_in("bind v \"ds_view_use_cl_bob 1\""),
            vec![(
                "ds_view_use_cl_bob".to_string(),
                "ds_view_follow_cl_bob".to_string()
            )]
        );
        assert!(old_names_in("ds_view_follow_cl_bob 1").is_empty());
        assert!(old_names_in("xdodstudio_hide_scoreboard 1").is_empty());
    }

    #[test]
    fn only_a_passed_on_ds_name_sets_its_new_name() {
        assert_eq!(
            passed_on_to("DS_View_Use_Cl_Bob"),
            Some("ds_view_follow_cl_bob")
        );
        // Its meaning changed, so the hook sets nothing (#1877).
        assert_eq!(passed_on_to("ds_hud_hide_hints"), None);
        // The game knows no `dodstudio_` name.
        assert_eq!(passed_on_to("dodstudio_pov_live_bob"), None);
        assert_eq!(passed_on_to("ds_view_follow_cl_bob"), None);
        assert_eq!(passed_on_to("mirv_fov"), None);
    }

    #[test]
    fn a_command_is_migrated_word_by_word() {
        assert_eq!(
            migrated("dodstudio_hide_scoreboard 1").as_deref(),
            Some("ds_hud_hide_scoreboard 1")
        );
        assert_eq!(
            migrated("dodstudio_deathmsg block !76561197962734863;dodstudio_spec_lock 1")
                .as_deref(),
            Some("ds_hud_deathmsg block !76561197962734863;ds_spec_lock 1")
        );
        assert_eq!(migrated("mirv_fov 90"), None);
        assert_eq!(migrated("ds_spec_lock 1"), None);
        assert_eq!(migrated("echo dodstudio_hd/world"), None);
    }
}
