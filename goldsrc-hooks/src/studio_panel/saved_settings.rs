//! What the window keeps in its folder, `dodstudio_ui`: the layout files it
//! writes (`defaults.txt` notes them), and `settings.cfg`, what the Settings
//! tab saved until #1825.
//!
//! The tab only tries settings now (`tried_settings`), so nothing in
//! `settings.cfg` is applied any more. It holds choices the player made, so
//! it is never deleted either: the player is told, and can copy the settings
//! as commands for a config. Once that is done, or there is nothing in it to
//! tell, the file is renamed, so that neither the game nor Studio
//! (`native::game_config::saved_in_game`) brings it up again.

use lock_recover::lock_or_recover;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::*;
use crate::setting_commands::{SettingValue, is_plain_value};
use crate::settings_tab::same_value;

/// One line of the saved settings file: `name value`, `name` a plain cvar
/// name and `value` a plain value, so that a copied line can never run
/// anything else. A renamed name an older DLL saved (#555's `dodstudio_*` and
/// the `ds_` renames since, `old_names.rs`) reads as the name that replaced
/// it.
fn settings_line(line: &str) -> Option<SettingValue> {
    let (name, value) = line.trim().split_once(' ')?;
    let value = value.trim();
    let name = plain_cvar_name(name)?;
    is_plain_value(value).then(|| (crate::names::current_name(name).into_owned(), value.into()))
}

/// The settings in the saved file `text` that the game isn't at (`live` gives
/// the text it has for a name, `None` for a name it doesn't know), each once,
/// at its last line's value. One the game already has, or no longer knows, is
/// nothing the player lost.
fn unused_settings(text: &str, live: impl Fn(&str) -> Option<String>) -> Vec<SettingValue> {
    let lines: Vec<SettingValue> = text.lines().filter_map(settings_line).collect();
    lines
        .iter()
        .enumerate()
        .filter(|(i, (name, _))| !lines[i + 1..].iter().any(|(later, _)| later == name))
        .filter(|(_, (name, value))| live(name).is_some_and(|now| !same_value(&now, value)))
        .map(|(_, setting)| setting.clone())
        .collect()
}

/// Why the file `text` is retired without asking, for the log: with the lines
/// in it whose setting the game doesn't know, since nothing else names them.
fn retired_unasked(text: &str, live: impl Fn(&str) -> Option<String>) -> String {
    let unknown: Vec<String> = text
        .lines()
        .filter_map(settings_line)
        .filter(|(name, _)| live(name).is_none())
        .map(|(name, value)| format!("{name} {value}"))
        .collect();
    let why = "the game is at everything in it that it knows";
    if unknown.is_empty() {
        why.to_string()
    } else {
        format!("{why}, and doesn't know {}", unknown.join(", "))
    }
}

/// Where the Settings tab used to save.
fn settings_path() -> PathBuf {
    res_dir().join("settings.cfg")
}

/// The saved settings no longer in use, until the player copies them.
static UNUSED: std::sync::Mutex<Vec<SettingValue>> = std::sync::Mutex::new(Vec::new());
/// How many [`UNUSED`] holds, for the tab to read every frame.
static UNUSED_COUNT: AtomicUsize = AtomicUsize::new(0);
static LOOKED: AtomicBool = AtomicBool::new(false);
/// How long the game has drawn frames for, and when the last one was.
static DRAWN: std::sync::Mutex<(Duration, Option<Instant>)> =
    std::sync::Mutex::new((Duration::ZERO, None));
/// How long it has to have drawn before looking. The game runs `config.cfg`,
/// and the configs it execs, only once it is done with its command line
/// (docs/goldsrc_dod_quirks.md, "Command Precedence"), which can be after the
/// first frames when a demo is named there.
const LOOK_AFTER: Duration = Duration::from_secs(5);
/// The most one frame counts for, so that a long map load, one frame to the
/// hook, can't use the wait up before the configs run.
const LONGEST_FRAME: Duration = Duration::from_millis(100);

/// Counts a frame drawn at `now` into `drawn`; whether that makes
/// [`LOOK_AFTER`].
fn drawn_long_enough(drawn: &mut (Duration, Option<Instant>), now: Instant) -> bool {
    if let Some(last) = drawn.1.replace(now) {
        drawn.0 += now.duration_since(last).min(LONGEST_FRAME);
    }
    drawn.0 >= LOOK_AFTER
}

/// How many saved settings wait to be copied.
pub(super) fn unused_count() -> usize {
    UNUSED_COUNT.load(Ordering::Relaxed)
}

/// Looks once, after [`LOOK_AFTER`] of frames with our cvars there, when the
/// game's configs have run, for settings an earlier version's Settings tab
/// saved, and tells the player that they aren't used any more.
pub(super) fn tell_about_saved_settings() {
    if LOOKED.load(Ordering::Relaxed) || live_value(VIEWDEMO_NAME).is_none() {
        return;
    }
    if !drawn_long_enough(&mut lock_or_recover(&DRAWN), Instant::now()) {
        return;
    }
    LOOKED.store(true, Ordering::Relaxed);
    // No file: nothing was ever saved, or it was copied since.
    let Ok(text) = std::fs::read_to_string(settings_path()) else {
        return;
    };
    let unused = unused_settings(&text, live_text);
    if unused.is_empty() {
        retire_file(&retired_unasked(&text, live_text));
        return;
    }
    let list = unused
        .iter()
        .map(|(name, value)| format!("{name} {value}"))
        .collect::<Vec<_>>()
        .join(", ");
    unsafe {
        crate::debug::report(&format!(
            "studio_panel: not applied, saved by an earlier version in {}: {list}",
            settings_path().display()
        ))
    };
    crate::commands::console_notice(&format!("{}: {list}\n", unused_text(unused.len())));
    crate::commands::console_notice(&copy_hint(settings_layout_is_edited()));
    UNUSED_COUNT.store(unused.len(), Ordering::Relaxed);
    *lock_or_recover(&UNUSED) = unused;
}

/// The line about them, on the tab and in the console.
pub(super) fn unused_text(count: usize) -> String {
    match count {
        1 => "1 setting you saved before isn't used any more".to_string(),
        n => format!("{n} settings you saved before aren't used any more"),
    }
}

/// How to keep them. `edited`: the player's own `Settings.res`, from before
/// the button existed, stands.
fn copy_hint(edited: bool) -> String {
    let reset = if edited {
        format!(
            " Your edited layout of the tab doesn't have the button: \"{NAME} reset\" puts every tab's own layout back."
        )
    } else {
        String::new()
    };
    format!(
        "The Settings tab only tries settings now. Its \"Copy old settings\" button copies them as commands, for autoexec.cfg or a cfg of your own. If config.cfg or a cfg it runs sets one too, change it there: they run after autoexec.cfg.{reset}\n"
    )
}

/// Whether the tab keeps a `Settings.res` the player edited, without the
/// button. An unedited older one is replaced as the window opens.
fn settings_layout_is_edited() -> bool {
    let (_, file, default) = PAGES[SETTINGS_PAGE].res;
    let on_disk = std::fs::read_to_string(res_dir().join(file)).ok();
    let noted = noted_layouts().into_iter().find(|(f, _)| f == file);
    lacks_the_button(on_disk.as_deref(), noted.map(|(_, hash)| hash), default)
}

fn lacks_the_button(on_disk: Option<&str>, noted: Option<u32>, default: &str) -> bool {
    on_disk.is_some_and(|text| !text.contains(crate::settings_tab::COPY_SAVED_COMMAND))
        && !res_to_write(false, on_disk, noted, default)
}

/// Copies the saved settings no longer in use to the clipboard as commands,
/// and retires their file once they are there.
pub(super) fn copy_saved_settings() {
    let mut unused = lock_or_recover(&UNUSED);
    if unused.is_empty() || !copy(&unused, copied_old_text(unused.len())) {
        return;
    }
    if !retire_file("copied") {
        tell(RENAME_FAILED.to_string());
    }
    unused.clear();
    UNUSED_COUNT.store(0, Ordering::Relaxed);
}

/// Renames the saved settings file, never deleting it, so that the player
/// isn't told about it again; logs `why`. Returns whether it was renamed.
fn retire_file(why: &str) -> bool {
    let from = settings_path();
    let to = kept_name(|name| res_dir().join(name).exists()).map(|name| res_dir().join(name));
    let (renamed, outcome) = match to {
        Some(to) => match std::fs::rename(&from, &to) {
            Ok(()) => (true, format!("{} is {} now", from.display(), to.display())),
            Err(e) => (false, format!("could not rename {}: {e}", from.display())),
        },
        None => (
            false,
            format!("too many old ones beside {}", from.display()),
        ),
    };
    unsafe { crate::debug::report(&format!("studio_panel: old settings: {why}; {outcome}")) };
    renamed
}

const RENAME_FAILED: &str = "Copied. Rename settings.cfg yourself: DoD Studio couldn't.";

fn copied_old_text(count: usize) -> String {
    match count {
        1 => "Copied 1 old setting, for autoexec.cfg or your own cfg.".to_string(),
        n => format!("Copied {n} old settings, for autoexec.cfg or your own cfg."),
    }
}

/// What to call the copied file: `settings_old.cfg`, or the first numbered
/// one after it that isn't `taken`, so that no earlier one is replaced.
fn kept_name(taken: impl Fn(&str) -> bool) -> Option<String> {
    std::iter::once("settings_old.cfg".to_string())
        .chain((2..100).map(|n| format!("settings_old_{n}.cfg")))
        .find(|name| !taken(name))
}

/// What each layout file held when this DLL (or an earlier one) wrote it:
/// `<file> <fnv1a>` per line, in `dodstudio_ui/defaults.txt`.
const DEFAULTS_FILE: &str = "defaults.txt";

/// What [`DEFAULTS_FILE`] notes: each layout file and its hash as written.
fn noted_layouts() -> Vec<(String, u32)> {
    std::fs::read_to_string(res_dir().join(DEFAULTS_FILE))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (file, hash) = l.split_once(' ')?;
            Some((file.to_string(), u32::from_str_radix(hash.trim(), 16).ok()?))
        })
        .collect()
}

/// FNV-1a 32 of `text` with its `\r`s left out, so a layout file whose line
/// endings changed still matches what was written.
fn fnv1a(text: &str) -> u32 {
    let lines: Vec<&[u8]> = text.split('\r').map(str::as_bytes).collect();
    analysis::fnv1a::fnv1a32(&lines)
}

/// Which layouts to write, given what is on disk and what was written there:
/// a missing file; on `reset`, every file; and a file still exactly as an
/// earlier DLL wrote it when this one's default differs (a new control).
/// A file edited since (build mode) is the user's and left alone.
fn res_to_write(
    reset: bool,
    on_disk: Option<&str>,
    written_before: Option<u32>,
    default: &str,
) -> bool {
    match on_disk {
        None => true,
        Some(_) if reset => true,
        Some(text) => fnv1a(text) != fnv1a(default) && written_before == Some(fnv1a(text)),
    }
}

/// Writes each default layout that is missing, still as an earlier DLL wrote
/// it but changed since, or (on `reset`) all of them, and says what it wrote.
/// Never touches a file edited since: build-mode edits are the user's.
pub(super) fn ensure_res(reset: bool) -> Result<Option<String>, String> {
    let dir = res_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let mut stamps = noted_layouts();
    let mut written = Vec::new();
    let layouts = [WINDOW_RES, FORM_RES]
        .into_iter()
        .chain(PAGES.iter().map(|p| p.res));
    for (_, file, default) in layouts {
        let path = dir.join(file);
        let on_disk = std::fs::read_to_string(&path).ok();
        let before = stamps.iter().find(|(f, _)| f == file).map(|(_, h)| *h);
        let write = res_to_write(reset, on_disk.as_deref(), before, default);
        if write {
            std::fs::write(&path, default)
                .map_err(|e| format!("could not write {}: {e}", path.display()))?;
            written.push(file);
        }
        // Note what this file holds when it is ours: just written, or still
        // the default this DLL would write.
        if write
            || on_disk
                .as_deref()
                .is_some_and(|t| fnv1a(t) == fnv1a(default))
        {
            stamps.retain(|(f, _)| f != file);
            stamps.push((file.to_string(), fnv1a(default)));
        }
    }
    let text: String = stamps
        .iter()
        .map(|(f, h)| format!("{f} {h:08x}\n"))
        .collect();
    let _ = std::fs::write(dir.join(DEFAULTS_FILE), text);
    Ok((!written.is_empty()).then(|| format!("wrote {} to {}", written.join(", "), dir.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setting(name: &str, value: &str) -> SettingValue {
        (name.to_string(), value.to_string())
    }

    #[test]
    fn the_settings_file_only_holds_cvar_value_lines() {
        assert_eq!(settings_line("hud_draw 0"), Some(setting("hud_draw", "0")));
        assert_eq!(settings_line("hud_draw 0;quit"), None);
        assert_eq!(settings_line("hud_draw;quit 0"), None);
        assert_eq!(settings_line("quit"), None);
    }

    /// #555 and later renames: a line an older DLL saved is copied under the
    /// name the game knows now.
    #[test]
    fn an_old_name_reads_as_the_one_that_replaced_it() {
        let old = format!("{}hide_scoreboard 1", crate::names::OLD_PREFIX);
        assert_eq!(
            settings_line(&old),
            Some(setting(console_name!("hud_hide_scoreboard"), "1"))
        );
        assert_eq!(
            settings_line("ds_view_use_cl_bob 1"),
            Some(setting(console_name!("view_follow_cl_bob"), "1"))
        );
    }

    #[test]
    fn only_saved_settings_the_game_is_not_at_are_unused() {
        let live = |name: &str| {
            let value = match name {
                "hud_draw" => "1.000000",
                "r_drawviewmodel" => "1",
                "ds_view_follow_cl_bob" => "0",
                "con_color" => "255 155 50",
                _ => return None,
            };
            Some(value.to_string())
        };
        // The game already has the first; the last, no version knows.
        let text = "hud_draw 1\njunk\nr_drawviewmodel 0\nds_gone 1\n";
        assert_eq!(
            unused_settings(text, live),
            [setting("r_drawviewmodel", "0")]
        );
        // The game's value needn't be a plain one to differ.
        assert_eq!(
            unused_settings("con_color 1\n", live),
            [setting("con_color", "1")]
        );
        // One setting under both its names: the later line is the one that
        // applied, and it is listed once.
        let both = "ds_view_follow_cl_bob 0\nds_view_use_cl_bob 1\n";
        assert_eq!(
            unused_settings(both, live),
            [setting("ds_view_follow_cl_bob", "1")]
        );
        let both = "ds_view_use_cl_bob 1\nds_view_follow_cl_bob 0\n";
        assert_eq!(unused_settings(both, live), []);
    }

    #[test]
    fn only_a_player_with_an_edited_layout_is_told_to_reset() {
        let (old, ours) = ("an old layout", include_str!("../../ui/Settings.res"));
        assert!(!lacks_the_button(None, None, ours));
        assert!(!lacks_the_button(Some(ours), Some(fnv1a(ours)), ours));
        // As an earlier version wrote it: replaced as the window opens.
        assert!(!lacks_the_button(Some(old), Some(fnv1a(old)), ours));
        assert!(lacks_the_button(Some("edited"), Some(fnv1a(old)), ours));
        assert!(copy_hint(true).contains("ds_ui_panel reset"));
        assert!(!copy_hint(false).contains("reset"));
    }

    #[test]
    fn a_long_load_does_not_use_the_wait_up() {
        let start = Instant::now();
        let mut drawn = (Duration::ZERO, None);
        assert!(!drawn_long_enough(&mut drawn, start));
        let loaded = start + Duration::from_secs(30);
        assert!(!drawn_long_enough(&mut drawn, loaded));
        // The load counted as 0.1 s: 4.9 s of 10 ms frames to go.
        let frame = Duration::from_millis(10);
        let wait = (1..).find(|n| drawn_long_enough(&mut drawn, loaded + frame * *n));
        assert_eq!(wait, Some(490));
    }

    #[test]
    fn a_file_retired_unasked_logs_the_settings_the_game_does_not_know() {
        let live = |name: &str| (name == "hud_draw").then(|| "1".to_string());
        assert!(!retired_unasked("hud_draw 1\n", live).contains("doesn't know"));
        assert!(
            retired_unasked("hud_draw 1\nds_gone 1\n", live).ends_with("doesn't know ds_gone 1")
        );
    }

    #[test]
    fn copying_twice_never_replaces_an_earlier_old_file() {
        assert_eq!(kept_name(|_| false).as_deref(), Some("settings_old.cfg"));
        assert_eq!(
            kept_name(|n| n == "settings_old.cfg").as_deref(),
            Some("settings_old_2.cfg")
        );
        assert_eq!(kept_name(|_| true), None);
    }

    #[test]
    fn the_lines_about_old_settings_fit_theirs() {
        assert!(unused_text(1).starts_with("1 setting you saved before isn't"));
        for text in [
            unused_text(99),
            copied_old_text(99),
            RENAME_FAILED.to_string(),
        ] {
            assert!(
                text.chars().count() <= crate::settings_tab::NOTE_FITS,
                "{text}"
            );
        }
    }

    #[test]
    fn a_layout_is_rewritten_only_while_it_is_still_ours() {
        let (old, new, edited) = ("a 1", "a 2", "a 1 moved");
        // Missing: written.
        assert!(res_to_write(false, None, None, new));
        // As an earlier DLL wrote it, and the default changed: upgraded.
        assert!(res_to_write(false, Some(old), Some(fnv1a(old)), new));
        // Edited in build mode since: left alone.
        assert!(!res_to_write(false, Some(edited), Some(fnv1a(old)), new));
        // Never stamped (written before stamps existed): left alone.
        assert!(!res_to_write(false, Some(old), None, new));
        // Already the default: nothing to do.
        assert!(!res_to_write(false, Some(new), Some(fnv1a(new)), new));
        // Reset writes regardless.
        assert!(res_to_write(true, Some(edited), None, new));
        // Line endings don't count as an edit.
        assert_eq!(fnv1a("a\r\nb"), fnv1a("a\nb"));
    }
}
