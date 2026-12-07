//! The `ds_` names renamed since #555 (the `ds_` rows of `old_names.rs`)
//! as console commands that only say the new name (#1857).
//!
//! A cfg line with a renamed name (`ds_view_use_cl_bob 1`) used to do nothing
//! and print nothing while a demo played. Studio's Commands tab only warns
//! about the configs the game runs at start, so a cfg run by hand or from a
//! bind, a map cfg (`ds_map_run_cfgs`) and the hook used without Studio got
//! no word at all. Each old name is now a command that prints
//! "<old> is now <new>" and sets nothing: it is not an alias (#555 gave the
//! game none), so the line still has to be changed to take effect.
//!
//! Only the `ds_` rows: the `dodstudio_` names went with #555's prefix
//! change, and Studio's warnings cover them. The old names are not in
//! `ui/Commands.txt` and so not in Studio's suggestions, which offer the new
//! name for an old one (`command_suggest.js`).
//!
//! Registered with the rest of the console surface (`commands::install`),
//! through the client's `pfnAddCommand`, the same slot on both engine
//! builds; nothing here touches `hw.dll`.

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
        .map(|(old, new)| format!("{old} is now {new}\n"))
}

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
    fn an_old_name_in_any_case_prints_its_new_name() {
        assert_eq!(
            notice("ds_view_use_cl_bob").as_deref(),
            Some("ds_view_use_cl_bob is now ds_view_follow_cl_bob\n")
        );
        assert_eq!(
            notice("DS_HUD_HIDE_HINTS").as_deref(),
            Some("ds_hud_hide_hints is now ds_hud_hide_mg_hint\n")
        );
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
