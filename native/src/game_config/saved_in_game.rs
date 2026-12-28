//! What the in-game DoD Studio window's Settings tab saved
//! (`dodstudio_ui/settings.cfg`) before it stopped saving (#1825).
//!
//! The hook applied the file at every start and doesn't any more, so a batch
//! can come out looking different from the last one. The report names those
//! settings until the player puts them in a config or in Initial Commands, or
//! copies them in the game (the hook renames the file then). Read-only.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::game_config::{cfg_scan::assigned_cvar, console_prefix::current_name};

/// One setting the tab saved, at its last saved value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedInGameRow {
    pub cvar: String,
    pub value: String,
}

/// The most of the file read.
const MAX_BYTES: u64 = 64 * 1024;

/// The settings saved in the game of `mod_dir` that none of `stated` (the
/// cvars the configs and Studio's lists set) names, in the order the file
/// has them. Empty with no file.
pub(crate) fn not_stated(mod_dir: &Path, stated: &[String]) -> Vec<SavedInGameRow> {
    let Some(path) = saved_file(mod_dir) else {
        return Vec::new();
    };
    if std::fs::metadata(&path).map_or(true, |m| m.len() > MAX_BYTES) {
        return Vec::new();
    }
    // Unreadable is as good as not there: the game could not read it either.
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut rows = saved_settings(&text);
    rows.retain(|row| !stated.iter().any(|s| s.eq_ignore_ascii_case(&row.cvar)));
    rows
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

    #[test]
    fn a_setting_a_config_or_an_initial_command_sets_is_not_reported() {
        let (root, dod) = game("stated");
        std::fs::write(dod.join("config.cfg"), "hud_draw \"1\"\n").unwrap();
        save(
            &root.join("dod_addon"),
            "hud_draw 0\nr_drawviewmodel 0\nds_hud_hide_scoreboard 1\n",
        );
        let report = |init: &[&str]| {
            cfg_report(CfgReportRequest {
                game_path: root.join("hl.exe").to_string_lossy().to_string(),
                init_commands: init.iter().map(|c| c.to_string()).collect(),
                ..Default::default()
            })
            .saved_in_game
        };
        assert_eq!(
            report(&[]),
            [
                row("r_drawviewmodel", "0"),
                row("ds_hud_hide_scoreboard", "1")
            ]
        );
        assert_eq!(
            report(&["r_drawviewmodel 1"]),
            [row("ds_hud_hide_scoreboard", "1")]
        );
    }

    /// The hook picks the folder, then reads the file there only.
    #[test]
    fn the_file_comes_from_the_folder_the_hook_reads() {
        let (root, dod) = game("folder");
        save(&dod, "fps_max 144\n");
        assert_eq!(not_stated(&dod, &[]), [row("fps_max", "144")]);
        std::fs::create_dir_all(root.join("dod_addon").join("dodstudio_ui")).unwrap();
        assert_eq!(not_stated(&dod, &[]), []);
    }
}
