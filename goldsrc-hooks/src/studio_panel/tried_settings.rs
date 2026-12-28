//! The Settings tab's changes: tried for this session only and never saved
//! (#1825). The player's own configs decide the look, so a setting worth
//! keeping is copied as a command for one of them.

use lock_recover::lock_or_recover;
use std::ffi::{CStr, CString};
use std::time::{Duration, Instant};

use crate::setting_commands::{SettingValue, as_commands, is_plain_value};
use crate::settings_tab::same_value;

/// A setting changed on the tab.
#[derive(Debug, Clone, PartialEq)]
struct Tried {
    name: String,
    /// Its value before the player changed it here (`None` when that could
    /// not be read): the last one something other than the tab gave it, as
    /// far as a click could tell.
    before: Option<String>,
    /// What the last click set, the value it found, and when it was.
    set: String,
    found: Option<String>,
    at: Instant,
    /// A demo started since the last click, so its Initial Commands and cfgs
    /// may have set the setting again.
    demo_since: bool,
    /// A click after such a demo found the tab's own value, which the demo may
    /// have set too: `before` can no longer say that nothing changed.
    unsure: bool,
}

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
/// while it doesn't exist.
fn any_text(name: &CStr) -> Option<String> {
    let engfuncs = crate::engine::engfuncs()?;
    // Safety: the engine's own cvar record, kept for the session; its
    // `string` is a valid C string while the cvar exists.
    unsafe {
        let cvar = (engfuncs.pfn_get_cvar_pointer)(name.as_ptr());
        if cvar.is_null() || (*cvar).string.is_null() {
            return None;
        }
        let text = CStr::from_ptr((*cvar).string).to_string_lossy();
        Some(text.trim().to_string())
    }
}

/// [`any_text`] when a plain command can set it, else `None`.
pub(super) fn cvar_text(name: &CStr) -> Option<String> {
    any_text(name).filter(|text| is_plain_value(text))
}

/// [`cvar_text`] by name.
pub(super) fn live_value(name: &str) -> Option<String> {
    cvar_text(&CString::new(name).ok()?)
}

/// [`any_text`] by name.
pub(super) fn live_text(name: &str) -> Option<String> {
    any_text(&CString::new(name).ok()?)
}

/// Sets `name` to `value` for this session, as a click on the tab does, and
/// remembers it for [`copy_tried`] and [`reset_tried`].
pub(super) fn try_setting(name: &str, value: &str) {
    remember(
        &mut lock_or_recover(&TRIED),
        name,
        value,
        live_value(name),
        Instant::now(),
    );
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

/// The engine runs a click's command a moment later: a second click within
/// this long may still find the value from before the first.
const QUICK_CLICK: Duration = Duration::from_secs(1);

/// Notes in `tried` that a click at `at` set `name` to `value` and found it
/// at `found`.
fn remember(tried: &mut Vec<Tried>, name: &str, value: &str, found: Option<String>, at: Instant) {
    let Some(entry) = tried.iter_mut().find(|t| t.name == name) else {
        tried.push(Tried {
            name: name.to_string(),
            before: found.clone(),
            set: value.to_string(),
            found,
            at,
            demo_since: false,
            unsure: false,
        });
        return;
    };
    let is = |value: &String| found.as_ref().is_some_and(|now| same_value(now, value));
    let quick = !entry.demo_since && at.duration_since(entry.at) < QUICK_CLICK;
    let is_ours = is(&entry.set) || (quick && entry.found.as_ref().is_some_and(is));
    if is_ours {
        entry.unsure |= entry.demo_since;
    } else {
        // The console, a config or a demo gave it this value since.
        entry.before.clone_from(&found);
        entry.unsure = false;
    }
    entry.set = value.to_string();
    entry.found = found;
    entry.at = at;
    entry.demo_since = false;
}

/// Notes that a demo starts: its Initial Commands and cfgs run with it.
pub(crate) fn demo_started() {
    note_demo(&mut lock_or_recover(&TRIED));
}

fn note_demo(tried: &mut [Tried]) {
    tried.iter_mut().for_each(|t| t.demo_since = true);
}

/// The settings in `tried` that aren't at their old value now, each with the
/// value it has (`live`): what the player sees is what is copied, whatever
/// the console or a demo's Initial Commands set since the click. One whose
/// old value is no longer sure is copied too: a line too many does no harm.
fn changed(tried: &[Tried], live: impl Fn(&str) -> Option<String>) -> Vec<SettingValue> {
    tried
        .iter()
        .filter_map(|t| {
            let now = live(&t.name)?;
            let same = t.before.as_ref().is_some_and(|b| same_value(b, &now));
            (t.unsure || !same).then(|| (t.name.clone(), now))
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

/// Puts every setting changed on the tab back to its value from before, and
/// forgets it. One whose old value isn't known stays as it is, and stays
/// listed for [`copy_tried`].
pub(super) fn reset_tried() {
    let mut tried = lock_or_recover(&TRIED);
    let changed = tried.len();
    tried.retain(|t| !t.before.as_ref().is_some_and(|value| run(&t.name, value)));
    let left = tried.len();
    drop(tried);
    tell(reset_text(changed - left, left));
}

/// Says `text` in the tab's note and in the console.
pub(super) fn tell(text: String) {
    crate::commands::console_print(&format!("{}: {text}\n", super::NAME));
    *lock_or_recover(&OUTCOME) = Some(text);
}

const NOTHING_TO_COPY: &str = "Nothing to copy: no setting here differs from before.";
const COPY_FAILED: &str = "Couldn't copy. The commands are in the console.";

/// Names the files that keep a `ds_` line. Never `config.cfg`: the game
/// rewrites it as it closes, without them.
fn copied_text(count: usize) -> String {
    match count {
        1 => "Copied 1 command, for autoexec.cfg or your own cfg.".to_string(),
        n => format!("Copied {n} commands, for autoexec.cfg or your own cfg."),
    }
}

/// `left` settings could not be put back.
fn reset_text(put_back: usize, left: usize) -> String {
    match (put_back, left) {
        (0, 0) => "Nothing to put back.".to_string(),
        (1, 0) => "1 setting is back to what it was.".to_string(),
        (n, 0) => format!("{n} settings are back to what they were."),
        (n, left) => format!("{n} put back, {left} not: the old value isn't known."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the tab remembers after `clicks`, (name, value set, value found),
    /// each well after the one before.
    fn after(clicks: &[(&str, &str, &str)]) -> Vec<Tried> {
        let mut tried = Vec::new();
        click(&mut tried, clicks);
        tried
    }

    fn click(tried: &mut Vec<Tried>, clicks: &[(&str, &str, &str)]) {
        for (name, value, found) in clicks {
            let last = tried.iter().map(|t| t.at).max();
            let at = last.unwrap_or_else(Instant::now) + 2 * QUICK_CLICK;
            remember(tried, name, value, Some(found.to_string()), at);
        }
    }

    /// What is copied while every setting is at `live`.
    fn copied(tried: &[Tried], live: &str) -> Vec<SettingValue> {
        changed(tried, |_| Some(live.to_string()))
    }

    fn setting(name: &str, value: &str) -> SettingValue {
        (name.to_string(), value.to_string())
    }

    #[test]
    fn only_settings_that_differ_from_before_are_copied_at_their_value_now() {
        let list = after(&[
            ("a", "1", "0"),
            ("b", "1", "0"),
            ("b", "0", "1"),
            ("c", "remacri", "ultrasharp"),
            ("gone", "1", "0"),
        ]);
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
            [setting("a", "1"), setting("c", "remacri")]
        );
    }

    #[test]
    fn quick_clicks_keep_the_value_from_before_the_first() {
        // The second pick comes before the engine ran the first.
        let mut list = Vec::new();
        let at = Instant::now();
        for (value, found) in [("1", "0"), ("2", "0"), ("3", "2")] {
            remember(&mut list, "a", value, Some(found.to_string()), at);
        }
        assert_eq!(list[0].before.as_deref(), Some("0"));
    }

    /// A box has two values, so one the console set is also the one the click
    /// before found.
    #[test]
    fn a_box_the_console_ticked_goes_back_to_ticked() {
        let list = after(&[("a", "1", "0"), ("a", "0", "1"), ("a", "0", "1")]);
        assert_eq!(list[0].before.as_deref(), Some("1"));
        assert_eq!(copied(&list, "0"), [setting("a", "0")]);
    }

    #[test]
    fn a_box_a_demo_ticked_goes_back_to_ticked() {
        let mut list = after(&[("a", "1", "0"), ("a", "0", "1")]);
        note_demo(&mut list);
        click(&mut list, &[("a", "0", "1")]);
        assert_eq!(list[0].before.as_deref(), Some("1"));
        assert_eq!(copied(&list, "0"), [setting("a", "0")]);
    }

    #[test]
    fn a_box_a_demo_put_back_and_clicked_twice_is_not_copied() {
        let mut list = after(&[("a", "1", "0")]);
        note_demo(&mut list);
        click(&mut list, &[("a", "1", "0"), ("a", "0", "1")]);
        assert_eq!(copied(&list, "0"), []);
    }

    #[test]
    fn a_value_set_elsewhere_becomes_the_one_from_before() {
        let list = after(&[("a", "1", "0"), ("a", "0", "4")]);
        assert_eq!(list[0].before.as_deref(), Some("4"));
        assert_eq!(copied(&list, "0"), [setting("a", "0")]);
    }

    /// The demo's Initial Commands may set just what the tab did: turning it
    /// off again is a change from what the player's setup gives.
    #[test]
    fn a_setting_changed_back_after_a_demo_load_is_still_copied() {
        let mut list = after(&[("a", "1", "0")]);
        note_demo(&mut list);
        click(&mut list, &[("a", "0", "1")]);
        assert_eq!(copied(&list, "0"), [setting("a", "0")]);

        let without_the_demo = after(&[("a", "1", "0"), ("a", "0", "1")]);
        assert_eq!(copied(&without_the_demo, "0"), []);
    }

    #[test]
    fn a_demo_that_sets_a_setting_back_leaves_nothing_to_copy() {
        let mut list = after(&[("a", "1", "0")]);
        note_demo(&mut list);
        assert_eq!(copied(&list, "0"), []);
    }

    #[test]
    fn a_setting_whose_old_value_was_not_plain_is_still_copied() {
        let mut list = Vec::new();
        remember(&mut list, "a", "1", None, Instant::now());
        assert_eq!(copied(&list, "1"), [setting("a", "1")]);
    }

    #[test]
    fn the_note_counts_in_words_and_fits_its_line() {
        assert_eq!(
            copied_text(1),
            "Copied 1 command, for autoexec.cfg or your own cfg."
        );
        assert_eq!(reset_text(1, 0), "1 setting is back to what it was.");
        for text in [
            crate::settings_tab::NOTE.to_string(),
            copied_text(99),
            reset_text(99, 0),
            reset_text(99, 99),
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
