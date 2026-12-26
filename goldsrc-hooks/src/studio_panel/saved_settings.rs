//! What the window keeps between launches: the Settings tab's changes
//! (`settings.cfg`) and the layout files it writes (`defaults.txt`).

use lock_recover::lock_or_recover;
use std::ffi::CStr;
use std::sync::atomic::Ordering;

use super::*;

/// One line of the saved settings file: `name value`, `name` a plain cvar
/// name and `value` a number or one plain word (an HD style, #899), so the
/// file can never run anything else. A
/// renamed name an older DLL saved (#555's `dodstudio_*` and the `ds_`
/// renames since, `old_names.rs`) reads as the name that replaced it: the
/// file is ours, so it moves to the new names rather than losing the user's
/// settings.
fn settings_line(line: &str) -> Option<(std::borrow::Cow<'_, str>, &str)> {
    let (name, value) = line.trim().split_once(' ')?;
    let value = value.trim();
    let word = !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    (bound_cvar(&format!("{CVAR_BOX_PREFIX}{name}")).is_some()
        && (value.parse::<f64>().is_ok() || word))
        .then(|| (crate::names::current_name(name), value))
}

/// The saved settings, `name value` per line, with `name` set to `value`.
fn settings_with(text: &str, name: &str, value: &str) -> String {
    let mut lines: Vec<String> = text
        .lines()
        .filter_map(settings_line)
        .filter(|(n, _)| n != name)
        .map(|(n, v)| format!("{n} {v}"))
        .collect();
    lines.push(format!("{name} {value}"));
    lines.join("\n") + "\n"
}

/// The saved settings with every renamed name (`old_names.rs`: #555's and
/// the `ds_` renames since) moved to its new name, or
/// `None` when no line has one, so the file is rewritten once at most. A
/// file holding both an old and a new name keeps the later line, the one
/// [`saved_value_in`] and the game (which runs them in order) end on.
fn migrated_settings(text: &str) -> Option<String> {
    text.lines()
        .any(|l| {
            settings_line(l).is_some_and(|(name, _)| !l.trim_start().starts_with(name.as_ref()))
        })
        .then(|| {
            let lines: Vec<_> = text.lines().filter_map(settings_line).collect();
            lines
                .iter()
                .enumerate()
                .filter(|(i, (n, _))| !lines[i + 1..].iter().any(|(later, _)| later == n))
                .map(|(_, (n, v))| format!("{n} {v}\n"))
                .collect()
        })
}

/// Where Settings-tab changes are kept between launches: our own file, never
/// the user's `config.cfg`.
fn settings_path() -> std::path::PathBuf {
    res_dir().join("settings.cfg")
}

/// The fault fixes, on by default with a switch each (#1933, #2042): their
/// cvars are registered with the saved value, so a saved `0` is in force
/// from the first frame on. [`apply_saved_settings`] runs through the
/// command buffer at the first frame, too late for a map load of a demo
/// named at launch (#1837 review) and after that frame's own reads (the
/// relight's calls in `hw.dll`, #2043 review). Each with the default it is
/// registered at without one, which Reset puts back.
pub(crate) const READ_AT_START: [(&str, &str); 8] = [
    (crate::lightmap_gamma::NAME, "1"),
    (crate::sprite_blend::NAME, "1"),
    (crate::lightmap_rebuild::NAME, "1"),
    (crate::env_models::NAME, "1"),
    (crate::spectator_chase_pvs::NAME, "1"),
    (crate::map_old_build::NAME, "1"),
    (crate::strafe_twitch::NAME, "1"),
    (crate::anim_fix::RECORDED_RESETS_NAME, "1"),
];

/// The value to register a [`READ_AT_START`] cvar at: the one saved in
/// `settings.cfg`, else its default. Runs at start-up, before any frame.
pub(crate) fn start_value(name: &str) -> String {
    let default = READ_AT_START
        .iter()
        .find(|(n, _)| *n == name)
        .map_or("0", |(_, d)| d);
    std::fs::read_to_string(settings_path())
        .ok()
        .and_then(|text| saved_value_in(&text, name))
        .unwrap_or_else(|| default.to_string())
}

/// `name`'s value in the saved settings `text`, the last line for it winning
/// as it does when they are applied.
fn saved_value_in(text: &str, name: &str) -> Option<String> {
    text.lines()
        .filter_map(settings_line)
        .rfind(|(n, _)| n == name)
        .map(|(_, v)| v.to_string())
}

/// Each cvar's value before the saved settings were applied, so Reset can
/// put it back.
static DEFAULTS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());
static SETTINGS_APPLIED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Applies the saved settings once, as soon as the engine can run commands
/// and our cvars exist, noting each cvar's value first.
pub(super) fn apply_saved_settings() {
    if SETTINGS_APPLIED.load(Ordering::Relaxed) {
        return;
    }
    let Some(engfuncs) = crate::engine::engfuncs() else {
        return;
    };
    // The cvars are registered with the rest of the hook's surface; wait
    // until ours is there.
    let Ok(probe) = std::ffi::CString::new(VIEWDEMO_NAME) else {
        return;
    };
    if unsafe { (engfuncs.pfn_get_cvar_pointer)(probe.as_ptr()) }.is_null() {
        return;
    }
    SETTINGS_APPLIED.store(true, Ordering::Relaxed);
    let Ok(text) = std::fs::read_to_string(settings_path()) else {
        return;
    };
    if let Some(migrated) = migrated_settings(&text) {
        let done = std::fs::write(settings_path(), migrated).is_ok();
        unsafe {
            crate::debug::report(&format!(
                "studio_panel: {} the renamed names ({}* and later renames) in {} to their new names",
                if done { "moved" } else { "could not move" },
                crate::names::OLD_PREFIX,
                settings_path().display()
            ))
        };
    }
    let mut defaults = lock_or_recover(&DEFAULTS);
    let mut applied = Vec::new();
    for (name, value) in text.lines().filter_map(settings_line) {
        let Ok(c_name) = std::ffi::CString::new(name.as_ref()) else {
            continue;
        };
        // A READ_AT_START cvar already holds the saved value: its default
        // is the one it is registered at without one.
        let registered = READ_AT_START
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, d)| d.to_string());
        if !defaults.iter().any(|(n, _)| *n == name)
            && let Some(before) = registered.or_else(|| cvar_text(&c_name))
        {
            defaults.push((name.to_string(), before));
        }
        if let Ok(line) = std::ffi::CString::new(format!("{name} {value}\n")) {
            crate::engine::client_cmd(&line);
        }
        applied.push(format!("{name} {value}"));
    }
    if !applied.is_empty() {
        unsafe {
            crate::debug::report(&format!(
                "studio_panel: applied saved settings from {}: {}",
                settings_path().display(),
                applied.join(", ")
            ))
        };
    }
}

/// A cvar's value as text (an HD style is a word, not a number), or `None`
/// while it doesn't exist or isn't one [`settings_line`] would keep.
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
    settings_line(&format!("{} {text}", name.to_string_lossy()))
        .is_some()
        .then_some(text)
}

/// Remembers a Settings-tab change for the next launch. `default_before` is
/// the value before DoD Studio first changed it, for Reset.
pub(super) fn save_setting(name: &str, value: &str, default_before: Option<String>) {
    if let Some(before) = default_before {
        let mut defaults = lock_or_recover(&DEFAULTS);
        if !defaults.iter().any(|(n, _)| n == name) {
            defaults.push((name.to_string(), before));
        }
    }
    let path = settings_path();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let _ = std::fs::create_dir_all(res_dir());
    let saved = std::fs::write(&path, settings_with(&text, name, value)).is_ok();
    unsafe {
        crate::debug::report(&format!(
            "studio_panel: Settings tab set {name} {value}, {} {}",
            if saved { "saved to" } else { "could not save" },
            path.display()
        ))
    };
}

/// Puts every saved setting back to its default ([`reset_value`]), and
/// forgets them.
pub(super) fn reset_settings() -> String {
    let defaults = std::mem::take(&mut *lock_or_recover(&DEFAULTS));
    for line in reset_lines(&defaults) {
        if let Ok(line) = std::ffi::CString::new(line + "\n") {
            crate::engine::client_cmd(&line);
        }
    }
    let _ = std::fs::remove_file(settings_path());
    format!("{} setting(s) back to their defaults", defaults.len())
}

/// The value Reset to defaults puts `name` back to: a `ds_` setting's own
/// default, the one `install` registers it at (`cvar_defaults.tsv`), even
/// when a console, Studio's Initial Commands or a `.cfg` had set it before
/// the tab or Use recommended saved it (#1824: three recommended fixes set
/// to 1 in the console stayed at 1). One with no fixed default
/// (`ds_hd_enabled`) and the game's own cvars (`hud_draw`,
/// `r_drawviewmodel`) go back to `before`, their value before DoD Studio
/// first changed them.
fn reset_value(name: &str, before: &str) -> String {
    registered_default(name).unwrap_or(before).to_string()
}

/// The default `install` registers the `ds_` setting `name` (any case) at,
/// read from the table baked into the DLL (`cvar_defaults.tsv`, which the
/// registration tests hold to `install`), or `None` for one the table leaves
/// out (`ds_hd_enabled`) and for the game's own cvars.
fn registered_default(name: &str) -> Option<&'static str> {
    let table: &'static [u8] = &crate::cvar_defaults::DODSTUDIO_CVAR_DEFAULTS;
    std::str::from_utf8(table)
        .ok()?
        .lines()
        .filter(|line| !line.starts_with('#'))
        .find_map(|line| {
            let (setting, default) = line.split_once('\t')?;
            setting
                .eq_ignore_ascii_case(name)
                .then(|| default.strip_prefix('='))
                .flatten()
        })
}

/// The `name value` commands Reset runs for each remembered `(name, before)`.
fn reset_lines(defaults: &[(String, String)]) -> Vec<String> {
    defaults
        .iter()
        .map(|(name, before)| format!("{name} {}", reset_value(name, before)))
        .collect()
}

/// Turns on each of the Settings tab's recommended fixes that is off, and
/// saves each that `settings.cfg` doesn't hold as on, as a click would, so it
/// is on at every later launch and Reset to defaults turns it off again; every
/// other setting is left as it is (#1824). One already on for the session
/// (Initial Commands or a `.cfg`) is saved at the value it has. Says how many
/// it turned on or saved.
pub(super) fn use_recommended() -> String {
    let is_on = |name: &str| {
        let Ok(c_name) = std::ffi::CString::new(name) else {
            return false;
        };
        crate::engine::engfuncs()
            .is_some_and(|e| unsafe { (e.pfn_get_cvar_float)(c_name.as_ptr()) } != 0.0)
    };
    let saved = std::fs::read_to_string(settings_path()).unwrap_or_default();
    let is_saved_on = |name: &str| {
        saved_value_in(&saved, name)
            .and_then(|v| v.parse::<f64>().ok())
            .is_some_and(|v| v != 0.0)
    };
    let steps = crate::settings_tab::recommended_to_turn_on(is_on, is_saved_on);
    for name in crate::settings_tab::RECOMMENDED {
        let set = steps.set.contains(name);
        let save = steps.save.contains(name);
        if !set && !save {
            continue;
        }
        let before = std::ffi::CString::new(*name)
            .ok()
            .and_then(|c_name| cvar_text(&c_name));
        if set && let Ok(line) = std::ffi::CString::new(format!("{name} 1\n")) {
            crate::engine::client_cmd(&line);
        }
        if save {
            let value = match &before {
                Some(on) if !set => on.clone(),
                _ => "1".to_string(),
            };
            save_setting(name, &value, before);
        }
    }
    let names = |list: &[&str]| {
        if list.is_empty() {
            "none".to_string()
        } else {
            list.join(", ")
        }
    };
    unsafe {
        crate::debug::report(&format!(
            "studio_panel: Use recommended turned on {} and saved {} of {}: turned on {}; saved {}",
            steps.set.len(),
            steps.save.len(),
            crate::settings_tab::RECOMMENDED.len(),
            names(&steps.set),
            names(&steps.save)
        ))
    };
    use_recommended_text(steps.count())
}

/// What Use recommended says in the console after turning on or saving
/// `turned_on`.
fn use_recommended_text(turned_on: usize) -> String {
    match turned_on {
        0 => "the recommended settings were already on".to_string(),
        1 => "1 recommended setting turned on".to_string(),
        n => format!("{n} recommended settings turned on"),
    }
}

/// What each layout file held when this DLL (or an earlier one) wrote it:
/// `<file> <fnv1a>` per line, in `dodstudio_ui/defaults.txt`.
const DEFAULTS_FILE: &str = "defaults.txt";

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
    let stamps_path = dir.join(DEFAULTS_FILE);
    let mut stamps: Vec<(String, u32)> = std::fs::read_to_string(&stamps_path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (file, hash) = l.split_once(' ')?;
            Some((file.to_string(), u32::from_str_radix(hash.trim(), 16).ok()?))
        })
        .collect();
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
    let _ = std::fs::write(&stamps_path, text);
    Ok((!written.is_empty()).then(|| format!("wrote {} to {}", written.join(", "), dir.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn use_recommended_says_how_many_it_turned_on() {
        assert_eq!(
            use_recommended_text(0),
            "the recommended settings were already on"
        );
        assert_eq!(use_recommended_text(1), "1 recommended setting turned on");
        assert_eq!(use_recommended_text(7), "7 recommended settings turned on");
    }

    #[test]
    fn a_settings_registered_default_is_read_from_the_table() {
        assert_eq!(
            registered_default(console_name!("hud_show_scope")),
            Some("0")
        );
        assert_eq!(registered_default("DS_HUD_SHOW_SCOPE"), Some("0"));
        assert_eq!(registered_default(crate::lightmap_gamma::NAME), Some("1"));
        assert_eq!(registered_default(crate::fast_load::NAME), Some("1"));
        assert_eq!(registered_default(crate::texture_hires::HD_NAME), None);
        assert_eq!(registered_default("r_drawviewmodel"), None);
    }

    /// The PC run's finding (#1824): three recommended fixes set to 1 in the
    /// console, then Use recommended, then Reset to defaults without a
    /// restart, left those three at 1, the value before the press. Reset puts
    /// every one of the seven back to 0.
    #[test]
    fn reset_turns_off_the_recommended_settings_a_console_turned_on() {
        use crate::settings_tab::RECOMMENDED;
        let console_on = &RECOMMENDED[..3];
        let steps = crate::settings_tab::recommended_to_turn_on(
            |name| console_on.contains(&name),
            |_| false,
        );
        // What Use recommended remembers for Reset: each one's value before
        // the press.
        let remembered: Vec<(String, String)> = RECOMMENDED
            .iter()
            .filter(|name| steps.set.contains(name) || steps.save.contains(name))
            .map(|name| {
                let before = if console_on.contains(name) { "1" } else { "0" };
                (name.to_string(), before.to_string())
            })
            .collect();
        assert_eq!(remembered.len(), RECOMMENDED.len());
        let want: Vec<String> = RECOMMENDED.iter().map(|name| format!("{name} 0")).collect();
        assert_eq!(reset_lines(&remembered), want);
    }

    /// Every other setting Reset covers goes back to the default the hook
    /// registers it at too, whatever a `.cfg` set before the tab saved it; a
    /// game cvar and `ds_hd_enabled`, with no fixed default of ours, go back
    /// to the value they had before.
    #[test]
    fn reset_puts_each_setting_back_to_its_registered_default() {
        let remembered = [
            (crate::fast_load::NAME, "16"),
            (crate::lightmap_gamma::NAME, "0"),
            (console_name!("hud_hide_scoreboard"), "1"),
            (crate::texture_hires::HD_NAME, "1"),
            ("r_drawviewmodel", "0"),
        ]
        .map(|(n, v)| (n.to_string(), v.to_string()));
        assert_eq!(
            reset_lines(&remembered),
            [
                format!("{} 1", crate::fast_load::NAME),
                format!("{} 1", crate::lightmap_gamma::NAME),
                format!("{} 0", console_name!("hud_hide_scoreboard")),
                format!("{} 1", crate::texture_hires::HD_NAME),
                "r_drawviewmodel 0".to_string(),
            ]
        );
    }

    #[test]
    fn the_settings_file_only_holds_cvar_number_lines() {
        assert_eq!(settings_line("hud_draw 0"), Some(("hud_draw".into(), "0")));
        assert_eq!(settings_line("hud_draw 0;quit"), None);
        assert_eq!(settings_line("quit"), None);
        let text = settings_with("hud_draw 0\njunk\nr_drawviewmodel 1\n", "hud_draw", "1");
        assert_eq!(text, "r_drawviewmodel 1\nhud_draw 1\n");
    }

    /// #555 renamed every name. The settings file is ours, so a line an older
    /// DLL saved still applies, under the new name, and is written back that
    /// way.
    /// The saved value a load-time fix starts at: the last line for it;
    /// nothing saved or a line that isn't a plain value, nothing read (#1837
    /// review).
    #[test]
    fn a_saved_value_is_read_by_its_name() {
        let name = crate::lightmap_gamma::NAME;
        let text = format!("{name} 0\nhud_draw 1\n{name} 1\n");
        assert_eq!(saved_value_in(&text, name).as_deref(), Some("1"));
        assert_eq!(saved_value_in("hud_draw 1\n", name), None);
        assert_eq!(saved_value_in("", name), None);
        let sprites = crate::sprite_blend::NAME;
        assert_eq!(
            saved_value_in(&format!("{sprites} 1;quit\n"), sprites),
            None
        );
    }

    #[test]
    fn saved_settings_with_the_old_prefix_read_as_the_new_names() {
        let old = format!("{}hide_scoreboard 1", crate::names::OLD_PREFIX);
        assert_eq!(
            settings_line(&old),
            Some((console_name!("hud_hide_scoreboard").into(), "1"))
        );
        assert_eq!(
            settings_line(&format!("{}spec_lock 1;quit", crate::names::OLD_PREFIX)),
            None
        );
        // The bare old prefix is no name at all, and other names pass as is.
        assert_eq!(
            settings_line(&format!("{} 1", crate::names::OLD_PREFIX)),
            Some((crate::names::OLD_PREFIX.into(), "1"))
        );
        assert_eq!(settings_line("hud_draw 0"), Some(("hud_draw".into(), "0")));

        let file = format!(
            "{old}\nhud_draw 0\n{}viewdemo_in_panel 0\njunk\n",
            crate::names::OLD_PREFIX
        );
        assert_eq!(
            migrated_settings(&file).as_deref(),
            Some("ds_hud_hide_scoreboard 1\nhud_draw 0\nds_ui_viewdemo_in_panel 0\n")
        );
        assert_eq!(
            migrated_settings("ds_hud_hide_scoreboard 1\nhud_draw 0\n"),
            None
        );
        // A `ds_` name renamed since #555 (#1847).
        assert_eq!(
            migrated_settings("ds_view_use_cl_bob 1\nhud_draw 0\n").as_deref(),
            Some("ds_view_follow_cl_bob 1\nhud_draw 0\n")
        );
        // Both names: the later line wins, read and rewritten alike, and the
        // file keeps one line for it.
        for (file, value) in [
            ("ds_view_follow_cl_bob 0\nds_view_use_cl_bob 1\n", "1"),
            (
                "ds_view_use_cl_bob 1\nhud_draw 0\nds_view_follow_cl_bob 0\n",
                "0",
            ),
        ] {
            let name = console_name!("view_follow_cl_bob");
            assert_eq!(saved_value_in(file, name).as_deref(), Some(value), "{file}");
            let moved = migrated_settings(file).expect("an old name");
            assert_eq!(
                saved_value_in(&moved, name).as_deref(),
                Some(value),
                "{moved}"
            );
            assert_eq!(moved.matches(name).count(), 1, "{moved}");
        }

        // Saving a setting over an old line replaces it instead of keeping both.
        assert_eq!(
            settings_with(&file, console_name!("hud_hide_scoreboard"), "0"),
            "hud_draw 0\nds_ui_viewdemo_in_panel 0\nds_hud_hide_scoreboard 0\n"
        );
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
