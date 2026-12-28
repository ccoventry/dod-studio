//! The Settings tab's changes: tried for this session only and never saved
//! (#1825). The player's own configs decide the look, so a setting worth
//! keeping is copied as a command for one of them.

use lock_recover::lock_or_recover;
use std::ffi::{CStr, CString};

use crate::setting_commands::{SettingValue, as_commands, is_plain_value};
use crate::settings_tab::same_value;

/// A setting changed on the tab, and its value just before the first change
/// (`None` when that could not be read).
type Tried = (String, Option<String>);

/// Every setting changed on the tab since the game started, or since Reset.
static TRIED: std::sync::Mutex<Vec<Tried>> = std::sync::Mutex::new(Vec::new());

/// What the last button on the tab did, shown in the note at its top until
/// the next change; `None` for the note's own text.
static OUTCOME: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The note at the top of the tab.
pub(super) fn note() -> String {
    lock_or_recover(&OUTCOME)
        .clone()
        .unwrap_or_else(|| crate::settings_tab::NOTE.to_string())
}

/// A cvar's value as text (an HD style is a word, not a number), or `None`
/// while it doesn't exist or holds something a plain command can't set.
pub(super) fn cvar_text(name: &CStr) -> Option<String> {
    let engfuncs = crate::engine::engfuncs()?;
    // Safety: the engine's own cvar record, kept for the session; its
    // `string` is a valid C string while the cvar exists.
    let text = unsafe {
        let cvar = (engfuncs.pfn_get_cvar_pointer)(name.as_ptr());
        if cvar.is_null() || (*cvar).string.is_null() {
            return None;
        }
        CStr::from_ptr((*cvar).string)
            .to_string_lossy()
            .trim()
            .to_string()
    };
    is_plain_value(&text).then_some(text)
}

/// [`cvar_text`] by name.
pub(super) fn live_value(name: &str) -> Option<String> {
    cvar_text(&CString::new(name).ok()?)
}

/// Sets `name` to `value` for this session, as a click on the tab does, and
/// remembers it for [`copy_tried`] and [`reset_tried`].
pub(super) fn try_setting(name: &str, value: &str) {
    remember(&mut lock_or_recover(&TRIED), name, live_value(name));
    *lock_or_recover(&OUTCOME) = None;
    let ran = run(name, value);
    unsafe {
        crate::debug::report(&format!(
            "studio_panel: Settings tab {} {name} {value} (this session only)",
            if ran { "set" } else { "could not set" }
        ))
    };
}

fn run(name: &str, value: &str) -> bool {
    CString::new(format!("{name} {value}\n")).is_ok_and(|line| crate::engine::client_cmd(&line))
}

/// Adds `name` with its value `before`, unless an earlier change did.
fn remember(tried: &mut Vec<Tried>, name: &str, before: Option<String>) {
    if !tried.iter().any(|(n, _)| n == name) {
        tried.push((name.to_string(), before));
    }
}

/// The settings in `tried` that aren't at their old value now, each with the
/// value it has (`live`): what the player sees is what is copied, whatever
/// the console or a demo's Initial Commands set since the click.
fn changed(tried: &[Tried], live: impl Fn(&str) -> Option<String>) -> Vec<SettingValue> {
    tried
        .iter()
        .filter_map(|(name, before)| {
            let now = live(name)?;
            let same = before.as_ref().is_some_and(|b| same_value(b, &now));
            (!same).then(|| (name.clone(), now))
        })
        .collect()
}

/// Copies the settings changed on the tab to the clipboard as commands, and
/// says so in the tab's note and the console.
pub(super) fn copy_tried() {
    let settings = changed(&lock_or_recover(&TRIED), live_value);
    if settings.is_empty() {
        tell(NOTHING_TO_COPY.to_string());
        return;
    }
    copy(&settings, copied_text(settings.len()));
}

/// Copies `settings` to the clipboard as commands. Says `copied` in the tab's
/// note, or that the clipboard could not be used; the console gets the
/// commands too, either way. Returns whether they are on the clipboard.
pub(super) fn copy(settings: &[SettingValue], copied: String) -> bool {
    let commands = as_commands(settings);
    let result = crate::clipboard::set_text(&commands);
    let done = result.is_ok();
    match result {
        Ok(()) => tell(copied),
        Err(why) => {
            unsafe { crate::debug::report(&format!("studio_panel: nothing copied -- {why}")) };
            tell(COPY_FAILED.to_string());
        }
    }
    crate::commands::console_print(&commands.replace('\r', ""));
    done
}

/// Puts every setting changed on the tab back to its value before the first
/// change, and forgets them.
pub(super) fn reset_tried() {
    let tried = std::mem::take(&mut *lock_or_recover(&TRIED));
    let put_back = tried
        .iter()
        .filter(|(name, before)| before.as_ref().is_some_and(|value| run(name, value)))
        .count();
    tell(reset_text(put_back));
}

/// Says `text` in the tab's note and in the console.
fn tell(text: String) {
    crate::commands::console_print(&format!("{}: {text}\n", super::NAME));
    *lock_or_recover(&OUTCOME) = Some(text);
}

const NOTHING_TO_COPY: &str = "Nothing to copy yet: change a setting here first.";
const COPY_FAILED: &str = "Couldn't copy. The commands are in the console.";

fn copied_text(count: usize) -> String {
    match count {
        1 => "Copied 1 command. Paste it in your config.".to_string(),
        n => format!("Copied {n} commands. Paste them in your config."),
    }
}

fn reset_text(count: usize) -> String {
    match count {
        0 => "Nothing to put back.".to_string(),
        1 => "1 setting is back to what it was.".to_string(),
        n => format!("{n} settings are back to what they were."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tried(settings: &[(&str, &str)]) -> Vec<Tried> {
        settings
            .iter()
            .map(|(n, v)| (n.to_string(), Some(v.to_string())))
            .collect()
    }

    #[test]
    fn a_setting_keeps_its_value_from_before_the_first_change() {
        let mut list = Vec::new();
        remember(&mut list, "hud_draw", Some("1".into()));
        remember(&mut list, "hud_draw", Some("0".into()));
        assert_eq!(list, tried(&[("hud_draw", "1")]));
    }

    #[test]
    fn only_settings_that_differ_from_before_are_copied_at_their_value_now() {
        let list = tried(&[("a", "0"), ("b", "0"), ("c", "ultrasharp"), ("gone", "0")]);
        let live = |name: &str| {
            let value = match name {
                "a" => "1",
                // Clicked on and off again; the engine may write it out.
                "b" => "0.000000",
                "c" => "remacri",
                _ => return None,
            };
            Some(value.to_string())
        };
        assert_eq!(
            changed(&list, live),
            [
                ("a".to_string(), "1".to_string()),
                ("c".to_string(), "remacri".to_string())
            ]
        );
    }

    #[test]
    fn a_setting_whose_old_value_was_not_plain_is_still_copied() {
        let list = vec![("a".to_string(), None)];
        assert_eq!(
            changed(&list, |_| Some("1".to_string())),
            [("a".to_string(), "1".to_string())]
        );
    }

    #[test]
    fn the_note_counts_in_words_and_fits_its_line() {
        assert_eq!(copied_text(1), "Copied 1 command. Paste it in your config.");
        for text in [
            crate::settings_tab::NOTE.to_string(),
            copied_text(99),
            reset_text(99),
            NOTHING_TO_COPY.to_string(),
            COPY_FAILED.to_string(),
        ] {
            assert!(
                text.chars().count() <= crate::settings_tab::NOTE_FITS,
                "{text}"
            );
        }
    }
}
