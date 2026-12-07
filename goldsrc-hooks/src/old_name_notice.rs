//! The `ds_` names renamed since #555 (the `ds_` rows of `old_names.rs`)
//! as console commands that only say the new name (#1857).
//!
//! Without this, a cfg line with a renamed name (`ds_view_use_cl_bob 1`)
//! does nothing and prints nothing while a demo plays, and Studio's Commands
//! tab only warns about the configs the game runs at start: a cfg run by
//! hand or from a bind, a map cfg (`ds_map_run_cfgs`) and the hook used
//! without Studio get no word. So each old name is a command that prints
//! "<old> is now <new>" and sets nothing: it is not an alias (#555 gave the
//! game none), so the line still has to be changed to take effect.
//!
//! Only the `ds_` rows: the `dodstudio_` names went with #555's prefix
//! change, and Studio's warnings cover them. The old names stay out of
//! `ui/Commands.txt`, the in-game window's list, so the player is never
//! shown one there; Studio's suggestions are built from `console_name!`
//! spellings, which these are not, and `console_renames.test.js` keeps them
//! out. Being commands, they do show in the game console's own type-ahead.
//!
//! Registered with the rest of the console surface (`commands::install`),
//! through the client's `pfnAddCommand`, the same slot on both engine
//! builds; nothing here touches `hw.dll`. That slot flags a command as the
//! client's, and the engine writes a flagged command's name into a demo
//! being recorded in live play, as it does for every `ds_` command.

use crate::names::console_name;
use crate::old_names::OLD_NAMES;

/// The `ds_` names renamed since #555, in `old_names.rs`'s order.
pub(crate) fn old_ds_names() -> Vec<&'static str> {
    OLD_NAMES
        .iter()
        .map(|(old, _)| *old)
        .filter(|old| old.starts_with(console_name!("")))
        .collect()
}

/// The line printed when `typed` (the name as the console got it, so any
/// case) is one of [`old_ds_names`]; `None` for any other name.
fn notice(typed: &str) -> Option<String> {
    OLD_NAMES
        .iter()
        .find(|(old, _)| old.starts_with(console_name!("")) && old.eq_ignore_ascii_case(typed))
        .map(|(old, new)| format!("{old} is now {new}{}\n", more_about(new)))
}

/// What a new name does not say on its own, keyed on the new name so no
/// old name is spelled outside `old_names.rs`. `ds_hud_hide_hints` also hid
/// the hint box, which has its own setting since #1819 (Studio's
/// `HINTS_FOLLOW_AH_NOTICE` says the same).
fn more_about(new: &str) -> String {
    if new == crate::mg_reload_hint::NAME {
        format!(
            ", which hides only the MG reload prompt; to hide the hint box set {} 1 and _ah 0",
            crate::hint_panel::NAME
        )
    } else {
        String::new()
    }
}

/// The handler every old name is registered with, for the registration
/// tests to tell it from any other.
#[cfg(test)]
pub(crate) const HANDLER: crate::engine::ConsoleCommandFn = command;

/// Registers every old `ds_` name as a command that runs [`command`].
pub(crate) fn install() {
    let names = old_ds_names();
    crate::commands::add_commands(&names, command);
    unsafe {
        crate::debug::report(&format!(
            "old_name_notice: registered {} renamed name(s) that print their new name",
            names.len()
        ))
    };
}

/// The handler every old name shares: which one ran is `argv[0]`.
unsafe extern "C" fn command() {
    let Some(typed) = crate::cmd_list::argv().into_iter().next() else {
        return;
    };
    if let Some(text) = notice(&typed) {
        crate::commands::console_print(&text);
        unsafe { crate::debug::report(&format!("old_name_notice: {}", text.trim_end())) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_ds_rows_of_the_table_are_registered() {
        let names = old_ds_names();
        assert!(names.contains(&"ds_view_use_cl_bob"));
        assert!(names.contains(&"ds_hud_hide_hints"));
        assert!(names.iter().all(|n| n.starts_with("ds_")));
        let ds_rows = OLD_NAMES
            .iter()
            .filter(|(old, _)| old.starts_with("ds_"))
            .count();
        assert_eq!(names.len(), ds_rows);
    }

    #[test]
    fn a_plain_rename_prints_one_sentence() {
        assert_eq!(
            notice("ds_view_use_cl_bob").as_deref(),
            Some("ds_view_use_cl_bob is now ds_view_follow_cl_bob\n")
        );
        assert_eq!(
            notice("DS_VIEW_USE_CL_BOB").as_deref(),
            Some("ds_view_use_cl_bob is now ds_view_follow_cl_bob\n")
        );
    }

    /// Following the first half alone would bring the hint box back without
    /// a word (#1819).
    #[test]
    fn the_hints_notice_also_names_the_hint_box_setting() {
        let text = notice("DS_HUD_HIDE_HINTS").unwrap();
        assert!(
            text.starts_with("ds_hud_hide_hints is now ds_hud_hide_mg_hint, "),
            "{text}"
        );
        assert!(
            text.contains(&format!("{} 1 and _ah 0", crate::hint_panel::NAME)),
            "{text}"
        );
        assert!(text.ends_with('\n') && text.matches('\n').count() == 1);
    }

    /// `more_about` keys its extra sentence on the new name, so a second old
    /// `ds_` name renamed to the MG prompt's setting would get the hint-box
    /// sentence too, whether or not it ever hid the hint box.
    #[test]
    fn only_one_renamed_name_gets_the_hint_box_sentence() {
        let rows = OLD_NAMES
            .iter()
            .filter(|(old, new)| old.starts_with("ds_") && *new == crate::mg_reload_hint::NAME)
            .count();
        assert_eq!(rows, 1);
    }

    #[test]
    fn a_new_name_or_a_dodstudio_name_prints_nothing() {
        assert_eq!(notice("ds_view_follow_cl_bob"), None);
        assert_eq!(notice("dodstudio_run_in_background"), None);
        assert_eq!(notice(""), None);
    }

    /// The console's autocomplete swaps a name that is the whole start of
    /// another for the longer one on space, so no old name may start
    /// another old name, nor its own new name start it or the reverse.
    #[test]
    fn no_old_name_is_the_whole_start_of_another() {
        let names = old_ds_names();
        for a in &names {
            for b in &names {
                assert!(a == b || !b.starts_with(a), "{a} starts {b}");
            }
        }
        for (old, new) in OLD_NAMES.iter().filter(|(o, _)| o.starts_with("ds_")) {
            assert!(
                !new.starts_with(old) && !old.starts_with(new),
                "{old} / {new}"
            );
        }
    }
}
