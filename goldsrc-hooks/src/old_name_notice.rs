//! The `ds_` names renamed since #555 (the `ds_` rows of `old_names.rs`)
//! as deprecated console commands that still work (#1877).
//!
//! A cfg line with a renamed name (`ds_view_use_cl_bob 1`) would otherwise
//! do nothing and print nothing while a demo plays, and Studio's Commands
//! tab only warns about the configs the game runs at start: a cfg run by
//! hand or from a bind, a map cfg (`ds_map_run_cfgs`) and the hook used
//! without Studio get no word. So each old name is a command that passes
//! its arguments on to the new name and prints "<old> is deprecated: it now
//! sets <new>. Use the new name." With no arguments it runs the new name
//! bare, which for a cvar echoes its value.
//!
//! A row in `MEANING_CHANGED` is not passed on: its new name does something
//! else, so it prints "<old> is now <new>" and sets nothing, as every old
//! name did before #1877 (#1857). `ds_hud_hide_hints` is the one today.
//!
//! ## How the value reaches the new name, and in what order
//!
//! `pfnClientCmd` (`engine::client_cmd`) is `Cbuf_AddText(line)` then
//! `Cbuf_AddText("\n")` on both engine builds (pre-Anniversary
//! `hw.dll+0xaa90`, 25th Anniversary `+0x1954a0`): it appends to the end of
//! `cmd_text`. Calling it from inside a command handler is safe, since
//! `Cbuf_Execute` takes the line out of the buffer before it runs it, which
//! is how `exec` and `alias` add text from their handlers; `demo_reload.rs`
//! does the same. But an appended line runs after everything already in the
//! buffer: the rest of the cfg being run, and any `exec` queued after it. In
//! `exec old.cfg; exec new.cfg`, a forwarded `ds_view_use_cl_bob 1` from
//! `old.cfg` would land after `new.cfg`'s own `ds_view_follow_cl_bob 0`, and
//! win. So a number for a cvar, which is what every renamed setting takes,
//! is set at once through the engine's `Cvar_SetValue` (`cl_enginefunc_t`
//! slot 37, the call DoD's own client sets cvars with), in order with the
//! lines around it. Only a new name that is a command, an argument that is
//! not a number, and the bare echo go through `pfnClientCmd`; they still run
//! in the same frame, before the hook's per-frame `commands::poll` reads the
//! settings (`Cbuf_Execute` runs all of `cmd_text` each frame, up to a
//! `wait`), but after the lines already queued. A cvar takes only its first
//! argument, as the engine's own `Cvar_Command` does.
//!
//! Each forwarded argument is quoted, and one that holds a quote, a `;` or a
//! control character is refused with a line saying so: in the queued line it
//! could end the quote or the command and run text the player never typed.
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
//! builds; nothing here touches `hw.dll`'s code. That slot flags a command as
//! the client's, and the engine writes a flagged command's name into a demo
//! being recorded in live play, as it does for every `ds_` command.

use std::ffi::CString;

use crate::names::console_name;
use crate::old_names::{MEANING_CHANGED, OLD_NAMES};

/// The `ds_` names renamed since #555, in `old_names.rs`'s order.
pub(crate) fn old_ds_names() -> Vec<&'static str> {
    OLD_NAMES
        .iter()
        .map(|(old, _)| *old)
        .filter(|old| old.starts_with(console_name!("")))
        .collect()
}

/// One renamed `ds_` name and the name that replaced it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    old: &'static str,
    new: &'static str,
}

/// The row of `typed` (the name as the console got it, so any case), or
/// `None` for any name that is not a renamed `ds_` one.
fn row(typed: &str) -> Option<Row> {
    OLD_NAMES
        .iter()
        .find(|(old, _)| old.starts_with(console_name!("")) && old.eq_ignore_ascii_case(typed))
        .map(|&(old, new)| Row { old, new })
}

/// Whether a line with this old name is passed on to its new name: every
/// row but those whose meaning changed (`MEANING_CHANGED`).
fn forwards(row: Row) -> bool {
    !MEANING_CHANGED
        .iter()
        .any(|changed| changed.eq_ignore_ascii_case(row.old))
}

/// The line a row that is not passed on prints.
fn note(row: Row) -> String {
    format!(
        "{} is now {}{}. This line set nothing.\n",
        row.old,
        row.new,
        more_about(row.new)
    )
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

/// What kind of name the new one is, which decides how a value reaches it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Cvar,
    Command,
}

/// The line every passed-on old name prints, before its new name runs.
fn deprecation(row: Row, target: Target) -> String {
    let verb = match target {
        Target::Cvar => "sets",
        Target::Command => "runs",
    };
    format!(
        "{} is deprecated: it now {verb} {}. Use the new name.\n",
        row.old, row.new
    )
}

/// How the arguments typed after an old name reach its new name.
#[derive(Debug, PartialEq)]
enum Forward {
    /// Set the new cvar to this at once (`Cvar_SetValue`), in order with the
    /// lines around it.
    SetNow(f32),
    /// Run this line through `pfnClientCmd`, after what is already queued.
    Queue(String),
    /// An argument the queued line could not carry safely.
    Refused,
}

/// What to do with `args` for a new name `new` of kind `target`: a number
/// for a cvar is set at once, anything else is queued as a line.
fn forward(new: &str, target: Target, args: &[String]) -> Forward {
    if target == Target::Cvar
        && let Some(value) = args.first().and_then(|arg| number(arg))
    {
        return Forward::SetNow(value);
    }
    match queued_line(new, args) {
        Some(line) => Forward::Queue(line),
        None => Forward::Refused,
    }
}

/// `arg` as a finite number, or `None` (`inf` and `nan` included, which
/// `Cvar_SetValue` would write as text the engine reads back differently).
fn number(arg: &str) -> Option<f32> {
    arg.parse::<f32>().ok().filter(|value| value.is_finite())
}

/// `new` with every argument in quotes and a newline, or `None` when an
/// argument holds a quote, a `;` or a control character: the tokenizer has
/// no escapes, so a quote would end the quoted argument, and a `;` or a
/// newline could end the command and start one the player never typed.
fn queued_line(new: &str, args: &[String]) -> Option<String> {
    let mut line = new.to_string();
    for arg in args {
        if arg.chars().any(|c| c == '"' || c == ';' || c.is_control()) {
            return None;
        }
        line.push_str(&format!(" \"{arg}\""));
    }
    line.push('\n');
    Some(line)
}

/// The line printed when [`forward`] refuses a row's arguments.
fn refusal(row: Row) -> String {
    format!(
        "{} was not passed on to {}: an argument holds a quote, a ; or a control character.\n",
        row.old, row.new
    )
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
            "old_name_notice: registered {} renamed name(s), {} of them passed on to the new name",
            names.len(),
            names
                .iter()
                .filter(|name| row(name).is_some_and(forwards))
                .count()
        ))
    };
}

/// The handler every old name shares: which one ran is `argv[0]`.
unsafe extern "C" fn command() {
    let argv = crate::cmd_list::argv();
    let Some((typed, args)) = argv.split_first() else {
        return;
    };
    let Some(row) = row(typed) else {
        return;
    };
    if !forwards(row) {
        let text = note(row);
        crate::commands::console_print(&text);
        unsafe { crate::debug::report(&format!("old_name_notice: {}", text.trim_end())) };
        return;
    }
    let target = target(row.new);
    crate::commands::console_print(&deprecation(row, target));
    let outcome = pass_on(row, target, args);
    unsafe {
        crate::debug::report(&format!(
            "old_name_notice: {} with {} argument(s) -> {outcome}",
            row.old,
            args.len()
        ))
    };
}

/// Hands `args` on to the row's new name as [`forward`] decides, printing a
/// line when they are refused, and returns what happened, for the log.
fn pass_on(row: Row, target: Target, args: &[String]) -> String {
    match forward(row.new, target, args) {
        Forward::SetNow(value) => {
            if set_now(row.new, value) {
                format!("set {} to {value} at once", row.new)
            } else {
                "the engine's function table is not available; nothing set".to_string()
            }
        }
        Forward::Queue(line) => {
            let queued = CString::new(line.as_str()).is_ok_and(|c| crate::engine::client_cmd(&c));
            if queued {
                format!("queued `{}`", line.trim_end())
            } else {
                "the engine's function table is not available; nothing run".to_string()
            }
        }
        Forward::Refused => {
            crate::commands::console_print(&refusal(row));
            "refused: an argument holds a quote, a ; or a control character".to_string()
        }
    }
}

/// Whether `new` is a cvar the engine knows; a command otherwise (or when
/// the engine's function table is not there yet, when nothing runs anyway).
fn target(new: &str) -> Target {
    let Some(engfuncs) = crate::engine::engfuncs() else {
        return Target::Command;
    };
    let Ok(name) = CString::new(new) else {
        return Target::Command;
    };
    // Safety: the engine's own lookup by name; it returns null for a name
    // that is no cvar.
    if unsafe { (engfuncs.pfn_get_cvar_pointer)(name.as_ptr()) }.is_null() {
        Target::Command
    } else {
        Target::Cvar
    }
}

/// Sets the cvar `new` to `value` through the engine's `Cvar_SetValue`. False
/// before the engine's function table is captured. Main thread only, inside
/// a command handler.
fn set_now(new: &str, value: f32) -> bool {
    let Some(engfuncs) = crate::engine::engfuncs() else {
        return false;
    };
    let Ok(name) = CString::new(new) else {
        return false;
    };
    // Safety: slot 37 of the engine's table, `Cvar_SetValue` on both builds
    // (`tools/verify_cmd_list_slots.py`); the engine copies the name's text.
    unsafe { (engfuncs.cvar_set_value)(name.as_ptr(), value) };
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_string()).collect()
    }

    fn bob() -> Row {
        row("ds_view_use_cl_bob").unwrap()
    }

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
    fn an_old_name_is_found_in_any_case() {
        let expected = Some(Row {
            old: "ds_view_use_cl_bob",
            new: "ds_view_follow_cl_bob",
        });
        assert_eq!(row("ds_view_use_cl_bob"), expected);
        assert_eq!(row("DS_VIEW_USE_CL_BOB"), expected);
        assert_eq!(row("Ds_View_Use_Cl_Bob"), expected);
    }

    #[test]
    fn a_new_name_or_a_dodstudio_name_is_no_row() {
        assert_eq!(row("ds_view_follow_cl_bob"), None);
        assert_eq!(row("dodstudio_run_in_background"), None);
        assert_eq!(row(""), None);
    }

    #[test]
    fn a_plain_rename_is_passed_on_with_a_deprecation_line() {
        assert!(forwards(bob()));
        assert_eq!(
            deprecation(bob(), Target::Cvar),
            "ds_view_use_cl_bob is deprecated: it now sets ds_view_follow_cl_bob. Use the new name.\n"
        );
        assert!(deprecation(bob(), Target::Command).contains("it now runs ds_view_follow_cl_bob."));
    }

    /// The order matters (module docs): a number for a cvar is set at once,
    /// not queued behind the rest of the cfg.
    #[test]
    fn a_number_for_a_cvar_is_set_at_once() {
        let new = bob().new;
        assert_eq!(
            forward(new, Target::Cvar, &args(&["1"])),
            Forward::SetNow(1.0)
        );
        assert_eq!(
            forward(new, Target::Cvar, &args(&["0"])),
            Forward::SetNow(0.0)
        );
        assert_eq!(
            forward(new, Target::Cvar, &args(&["0.25", "ignored"])),
            Forward::SetNow(0.25)
        );
        assert_eq!(
            forward(new, Target::Cvar, &args(&["-2"])),
            Forward::SetNow(-2.0)
        );
    }

    #[test]
    fn a_plain_rename_queues_the_new_name_with_the_same_arguments() {
        let new = bob().new;
        assert_eq!(
            forward(new, Target::Command, &args(&["1"])),
            Forward::Queue("ds_view_follow_cl_bob \"1\"\n".to_string())
        );
        assert_eq!(
            forward(new, Target::Command, &args(&["font", "Tahoma Bold"])),
            Forward::Queue("ds_view_follow_cl_bob \"font\" \"Tahoma Bold\"\n".to_string())
        );
        // Text, `inf` and `nan` for a cvar are no number to set.
        for word in ["on", "inf", "nan", ""] {
            assert_eq!(
                forward(new, Target::Cvar, &args(&[word])),
                Forward::Queue(format!("ds_view_follow_cl_bob \"{word}\"\n")),
                "{word}"
            );
        }
    }

    /// Typed bare, the new name runs bare: a cvar echoes its value.
    #[test]
    fn no_arguments_runs_the_new_name_bare() {
        for target in [Target::Cvar, Target::Command] {
            assert_eq!(
                forward(bob().new, target, &[]),
                Forward::Queue("ds_view_follow_cl_bob\n".to_string())
            );
        }
    }

    /// A quote would end the quoted argument and a `;` or a newline the
    /// command, so the rest would run as a line nobody typed.
    #[test]
    fn an_argument_that_could_break_out_of_its_quotes_is_refused() {
        let new = bob().new;
        for word in [
            "1\"; quit; \"",
            "1;quit",
            "a\nquit",
            "a\rb",
            "tab\there",
            "\u{7f}",
        ] {
            assert_eq!(
                forward(new, Target::Command, &args(&["ok", word])),
                Forward::Refused,
                "{word:?}"
            );
            assert_eq!(
                forward(new, Target::Cvar, &args(&[word])),
                Forward::Refused,
                "{word:?}"
            );
        }
        assert!(
            refusal(bob())
                .starts_with("ds_view_use_cl_bob was not passed on to ds_view_follow_cl_bob: ")
        );
    }

    /// Its new name hides only the MG prompt, so passing `1` on would bring
    /// the hint box back without a word (#1819).
    #[test]
    fn the_hide_hints_row_is_never_passed_on() {
        let hints = row("DS_HUD_HIDE_HINTS").unwrap();
        assert!(!forwards(hints));
        let text = note(hints);
        assert!(
            text.starts_with("ds_hud_hide_hints is now ds_hud_hide_mg_hint, "),
            "{text}"
        );
        assert!(
            text.contains(&format!("{} 1 and _ah 0", crate::hint_panel::NAME)),
            "{text}"
        );
        assert!(text.ends_with("This line set nothing.\n") && text.matches('\n').count() == 1);
    }

    /// Every row that is not passed on is a `ds_` row of the table, so a
    /// typo there can't leave the row it meant passed on.
    #[test]
    fn every_meaning_changed_name_is_a_renamed_ds_name() {
        let names = old_ds_names();
        for changed in MEANING_CHANGED {
            assert!(names.contains(changed), "{changed}");
        }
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

    /// The console's autocomplete swaps a name that is the whole start of
    /// another for the longer one on space, so no old name may start
    /// another old name, nor its own new name start it or the reverse.
    /// A new name that is itself an old one would also pass a line on twice.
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
            assert_eq!(row(new), None, "{new} is renamed again");
        }
    }
}
