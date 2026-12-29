//! What the in-game DoD Studio window's Settings tab saved
//! (`dodstudio_ui/settings.cfg`) before it stopped saving (#1825).
//!
//! The hook applied the file at every start, after the configs, and doesn't
//! any more, so a batch can come out looking different from the last one. The
//! report names the settings that make the difference until a command or a
//! config sets them, or the player copies them in the game (the hook renames
//! the file then). Read-only.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::game_config::cfg_scan::{StatedValue, assigned_cvar, same_value};
use crate::game_config::console_prefix::current_name;
use crate::game_config::cvar_defaults::{CvarDefaults, DOD_STUDIO};

/// One setting the tab saved, at its last saved value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedInGameRow {
    pub cvar: String,
    pub value: String,
}

/// The most of the file read.
const MAX_BYTES: u64 = 64 * 1024;

/// The settings saved in the game of `hl_exe`, whose game folder is `mod_dir`,
/// that a clip now records without, in the order the file has them. `stated`
/// is every value the configs and Studio's lists give before a clip. Empty
/// with no file.
pub(crate) fn not_in_use(
    hl_exe: &Path,
    mod_dir: &Path,
    stated: &[(String, Vec<StatedValue>)],
) -> Vec<SavedInGameRow> {
    let mut rows = saved_file(mod_dir).map_or_else(Vec::new, |path| read(&path));
    if rows.is_empty() {
        return rows;
    }
    // Studio ships the hook whose defaults this table holds.
    let defaults = CvarDefaults::for_install(hl_exe, Some(mod_dir), Some(DOD_STUDIO.as_bytes()));
    rows.retain(|row| {
        let values = stated
            .iter()
            .find(|(cvar, _)| cvar.eq_ignore_ascii_case(&row.cvar))
            .map_or(&[][..], |(_, values)| values);
        let default = defaults.get(&row.cvar).map(|d| d.value.as_str());
        makes_a_difference(&row.value, values, default)
    });
    rows
}

/// Whether a clip recorded with `saved` applied after the configs, as the
/// hook did, and doesn't without it. `stated` is every value stated for the
/// setting, in the order they run; a batch's own commands always ran after
/// `saved`, so with one of those nothing changed. An unknown `default` counts
/// as different.
fn makes_a_difference(saved: &str, stated: &[StatedValue], default: Option<&str>) -> bool {
    if stated.iter().any(|v| !v.source.is_config()) {
        return false;
    }
    let without = stated.last().map(|v| v.value.as_str()).or(default);
    without.is_none_or(|value| !same_value(value, saved))
}

/// The settings in the file at `path`; none when it is missing, unreadable
/// (the game could not read it either) or far too big to be ours.
fn read(path: &Path) -> Vec<SavedInGameRow> {
    if std::fs::metadata(path).map_or(true, |m| m.len() > MAX_BYTES) {
        return Vec::new();
    }
    saved_settings(&std::fs::read_to_string(path).unwrap_or_default())
}

/// The settings in the file's `text`, each once at the value of its last
/// line, a renamed one under its name now.
fn saved_settings(text: &str) -> Vec<SavedInGameRow> {
    let mut rows: Vec<SavedInGameRow> = Vec::new();
    for (name, value) in text.lines().filter_map(assigned_cvar) {
        let cvar = current_name(&name).unwrap_or(name);
        rows.retain(|row| !row.cvar.eq_ignore_ascii_case(&cvar));
        rows.push(SavedInGameRow { cvar, value });
    }
    rows
}

/// `settings.cfg` in the folder the hook picks (`studio_panel::res_dir`, in a
/// game started with `-addons` as Studio's are): `<mod>/dodstudio_ui` while
/// only `<mod>` has one, else `<mod>_addon/dodstudio_ui`.
fn saved_file(mod_dir: &Path) -> Option<PathBuf> {
    const UI_DIR: &str = "dodstudio_ui";
    let name = mod_dir.file_name()?;
    let in_addon = mod_dir
        .with_file_name(format!("{}_addon", name.to_string_lossy()))
        .join(UI_DIR);
    let in_mod = mod_dir.join(UI_DIR);
    let ui_dir = if in_mod.is_dir() && !in_addon.is_dir() {
        in_mod
    } else {
        in_addon
    };
    Some(ui_dir.join("settings.cfg"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_config::cfg_report::{CfgReportRequest, cfg_report};
    use crate::test_support::Scratch;

    fn row(cvar: &str, value: &str) -> SavedInGameRow {
        SavedInGameRow {
            cvar: cvar.to_string(),
            value: value.to_string(),
        }
    }

    /// A `dod` folder in a scratch game folder with an `hl.exe`.
    fn game(tag: &str) -> (Scratch, PathBuf) {
        let root = Scratch::new(format_args!("saved_in_game_{tag}"));
        let dod = root.join("dod");
        std::fs::create_dir_all(&dod).unwrap();
        std::fs::write(root.join("hl.exe"), b"").unwrap();
        (root, dod)
    }

    fn save(folder: &Path, text: &str) {
        let ui = folder.join("dodstudio_ui");
        std::fs::create_dir_all(&ui).unwrap();
        std::fs::write(ui.join("settings.cfg"), text).unwrap();
    }

    #[test]
    fn each_setting_is_listed_once_under_its_name_now() {
        assert_eq!(
            saved_settings("ds_view_use_cl_bob 1\nhud_draw 0\n\nhud_draw 1\n"),
            [row("ds_view_follow_cl_bob", "1"), row("hud_draw", "1")]
        );
    }

    /// What the report lists for `saved` with `config` and `init`.
    fn reported(tag: &str, saved: &str, config: &str, init: &[&str]) -> Vec<SavedInGameRow> {
        reported_with(tag, saved, &[("config.cfg", config)], init)
    }

    fn reported_with(
        tag: &str,
        saved: &str,
        configs: &[(&str, &str)],
        init: &[&str],
    ) -> Vec<SavedInGameRow> {
        let (root, dod) = game(tag);
        for (file, text) in configs {
            std::fs::write(dod.join(file), text).unwrap();
        }
        save(&root.join("dod_addon"), saved);
        cfg_report(CfgReportRequest {
            game_path: root.join("hl.exe").to_string_lossy().to_string(),
            init_commands: init.iter().map(|c| c.to_string()).collect(),
            ..Default::default()
        })
        .saved_in_game
    }

    #[test]
    fn a_saved_setting_nothing_else_sets_is_reported() {
        assert_eq!(
            reported("alone", "ds_hud_hide_scoreboard 1\n", "", &[]),
            [row("ds_hud_hide_scoreboard", "1")]
        );
    }

    /// The saved value ran after the configs and beat them.
    #[test]
    fn one_a_config_sets_to_another_value_is_reported() {
        let config = "hud_draw \"1\"\nr_drawviewmodel \"0\"\n";
        assert_eq!(
            reported("config", "hud_draw 0\nr_drawviewmodel 0\n", config, &[]),
            [row("hud_draw", "0")]
        );
    }

    /// `config.cfg` runs after `autoexec.cfg`, so its value is the one a clip
    /// records with.
    #[test]
    fn a_line_in_autoexec_does_not_hide_one_config_cfg_overrides() {
        let with = |tag: &str, autoexec: &str, movie: &str| {
            let configs = [
                ("autoexec.cfg", autoexec),
                ("config.cfg", "exec movie.cfg\n"),
                ("movie.cfg", movie),
            ];
            reported_with(tag, "r_drawviewmodel 0\n", &configs, &[])
        };
        assert_eq!(
            with(
                "autoexec_loses",
                "r_drawviewmodel 0\n",
                "r_drawviewmodel 1\n"
            ),
            [row("r_drawviewmodel", "0")]
        );
        assert_eq!(
            with("config_wins", "r_drawviewmodel 1\n", "r_drawviewmodel 0\n"),
            []
        );
    }

    #[test]
    fn one_an_initial_command_sets_is_not_reported() {
        let init = ["ds_hud_hide_scoreboard 0"];
        assert_eq!(
            reported("initial", "ds_hud_hide_scoreboard 1\n", "", &init),
            []
        );
    }

    #[test]
    fn one_saved_at_its_default_is_not_reported() {
        assert_eq!(
            reported("default", "ds_hud_hide_scoreboard 0\n", "", &[]),
            []
        );
    }

    /// The hook picks the folder, then reads the file there only.
    #[test]
    fn the_file_comes_from_the_folder_the_hook_reads() {
        let (root, dod) = game("folder");
        let listed = || saved_file(&dod).map(|path| read(&path));
        save(&dod, "fps_max 144\n");
        assert_eq!(listed(), Some(vec![row("fps_max", "144")]));
        std::fs::create_dir_all(root.join("dod_addon").join("dodstudio_ui")).unwrap();
        assert_eq!(listed(), Some(Vec::new()));
    }
}
