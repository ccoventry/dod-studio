// messages/settings.rs
// Activity-log lines of settings that are saved, fall back or move a file
// (`settings_cmd.rs`, `players_tab.rs`, `settings_manager.rs`,
// `project_convert.rs`, `executable_paths_cmd.rs`, `lib.rs`, `pc_id.rs`,
// `project_folders.rs`, `project_settings_snapshot.rs`) (#237).

use std::fmt::Display;
use std::path::Path;

use native::shared::paths::{APPDATA_DIR_NAME, AppDataMigration, LEGACY_APPDATA_DIR_NAME};
use native::utils::plural::counted;

pub const SAVED: &str = "[settings] saved";

/// What moving the app's data to its new folder did at this start (#257).
pub fn appdata_moved(migration: &AppDataMigration) -> String {
    format!(
        "📁 **Settings** — moved {} from %APPDATA%\\{} to %APPDATA%\\{}{}{} (#257)",
        counted(migration.moved.len(), "item", "items"),
        LEGACY_APPDATA_DIR_NAME,
        APPDATA_DIR_NAME,
        if migration.skipped.is_empty() {
            String::new()
        } else {
            format!(
                "; left {} already present at the destination",
                migration.skipped.len()
            )
        },
        if migration.failed.is_empty() {
            String::new()
        } else {
            format!("; FAILED to move {:?}", migration.failed)
        },
    )
}

/// HLAE's `ini` now names Studio's `ffmpeg`.
pub fn hlae_ffmpeg_linked(ini: &Path, ffmpeg: &Path) -> String {
    format!(
        "[hlae-ffmpeg] wrote {} pointing at {} — HLAE can now spawn FFmpeg for `mirv_movie_ffmpeg`.",
        ini.display(),
        ffmpeg.display()
    )
}

/// Settings migration 3 changed a used table's POV fallback (#1322).
pub const POV_OWN_SPRAY_RETIRED: &str =
    "[settings] POV fallback spray: \"Their own spray\" is gone, so it is now \"No spray\" (#1322)";

/// Studio gave the hints notice once, and a list held `ds_hud_hide_hints`
/// (#1819).
pub const HINTS_FOLLOW_AH_LISTS_RENAMED: &str = "[settings] Told the user once: the ds_hud_hide_hints in your lists is now ds_hud_hide_mg_hint (MG prompt only), and ds_hud_hints_follow_ah 1 with _ah 0 hides a demo's hints (#1819)";

/// Studio gave the hints notice once; no list held the old name (#1819).
pub const HINTS_FOLLOW_AH: &str = "[settings] Told the user once: ds_hud_hide_hints is now ds_hud_hide_mg_hint (MG prompt only), and ds_hud_hints_follow_ah 1 with _ah 0 hides a demo's hints (#1819)";

/// The settings file at `path` exists but couldn't be loaded (`why`), so
/// Studio starts with a fresh install's settings (#1820), except that it does
/// not finish clips by itself (#440). `copy` is where the
/// next save copies the file first, when it does; else that save replaces it.
pub fn file_unreadable_reset(path: &Path, why: impl Display, copy: Option<&Path>) -> String {
    let keep = match copy {
        Some(copy) => format!(
            "it is copied to {} before Studio next saves the settings",
            copy.display()
        ),
        None => "copy it somewhere now to keep it: Studio's next save of the settings replaces it"
            .to_string(),
    };
    format!(
        "⚠️ **Settings** — {} couldn't be read ({why}), so Studio started with a new install's settings, but leaves finishing clips off and render colours as in older versions; {keep}.",
        path.display()
    )
}

/// `file_unreadable_reset`'s reason for a file that opened but isn't a
/// settings object.
pub const NOT_A_SETTINGS_OBJECT: &str = "it isn't a JSON settings object";

pub fn players_table_not_written(err: impl Display) -> String {
    format!("⚠️ **Players** — {err}. The game keeps the table it last read.")
}

/// An unusable Game folder setting; `default` is the folder used instead.
pub fn game_folder_fell_back(err: impl Display, default: impl Display) -> String {
    format!(
        "⚠️ **Settings** — {err}. Using `{default}` until it is changed in Configuration → Paths (#402)."
    )
}

/// "Keep free on the Windows drive" (#1430) now keeps `bytes`.
pub fn windows_drive_keep_free(bytes: u64) -> String {
    format!(
        "[settings] Keep free on the Windows drive: {} (captures and renders skip the Windows drive once it would drop to this)",
        native::hlcr::take_cleanup::format_gb(bytes)
    )
}

/// Saved values this build can't read (a newer version's, or a damaged
/// file's), at these JSON pointers: they load as the default and are
/// written back until changed (#1580).
pub fn values_kept_unread(paths: &[&str]) -> String {
    format!(
        "[settings] {} can't be read by this version (a newer version's, or a damaged file) and {} the default; {} in the file until changed: {}",
        native::utils::plural::counted(paths.len(), "saved value", "saved values"),
        native::utils::plural::plural(paths.len(), "shows", "show"),
        native::utils::plural::plural(paths.len(), "it stays", "they stay"),
        paths.join(", ")
    )
}

/// The copy made before this save replaced a file from an older build or
/// an unreadable one (#1580, `settings_backup.rs`).
pub fn backed_up(copy: &Path) -> String {
    format!(
        "[settings] Copied the settings file to {} before saving over it",
        copy.display()
    )
}

/// `err` is `file_replace`'s text, which names the path.
pub fn backup_failed(err: impl Display) -> String {
    format!("⚠️ **Settings** — couldn't write a copy of the settings: {err}")
}

/// This version's copy, set aside before a save after another version
/// saved the file without a field the copy has (#1580).
pub fn copy_set_aside(aside: &Path) -> String {
    format!(
        "[settings] Another version saved the settings without some of this version's: kept this version's last copy as {}",
        aside.display()
    )
}

pub fn copy_not_written(copy: &Path, err: impl Display) -> String {
    format!("couldn't write {}: {err}", copy.display())
}

pub fn copy_removed(copy: &Path) -> String {
    format!(
        "[settings] Removed the old settings copy {}",
        copy.display()
    )
}

pub fn copy_not_removed(copy: &Path, err: impl Display) -> String {
    format!(
        "⚠️ **Settings** — couldn't remove the old settings copy {}: {err}",
        copy.display()
    )
}

pub fn project_switched(from: impl Display, to: impl Display) -> String {
    format!("📁 **Project** — switched {from} to {to}")
}

/// This PC's id couldn't be read from, or written to, the file it is kept in
/// beside settings.json (`pc_id.rs`, #1530).
pub fn pc_id_not_kept(path: &Path, err: impl Display) -> String {
    format!(
        "⚠️ **Settings** — this PC's id could not be kept in {}: {err}",
        path.display()
    )
}

/// The open project's own folders on this PC were taken (#1085); `refused`
/// of them were not full folder paths and are left out.
pub fn project_folders_taken(captures: usize, exports: usize, refused: usize) -> String {
    let left_out = if refused == 0 {
        String::new()
    } else {
        format!(", {refused} left out: not a full folder path")
    };
    format!(
        "📁 **Project** — its own folders on this PC: {captures} for captures, {exports} for clips{left_out}"
    )
}

/// Renders queued from a project took the name it has now, its file (#1085).
pub fn project_renders_follow(rows: usize, project: &str) -> String {
    let renders = if rows == 1 { "render" } else { "renders" };
    format!("📁 **Project** — {rows} {renders} in the list now follow the folders of {project}")
}

// ── The settings snapshot older projects start from (project_settings_snapshot.rs, #1085) ──

/// Why a file or a candidate can't be used as the snapshot.
pub const SNAPSHOT_NOT_A_SNAPSHOT: &str = "it has no `settings` block";

/// Why no snapshot is taken at a start whose settings.json couldn't be read.
pub const SNAPSHOT_NOT_FROM_RESET: &str =
    "the settings file couldn't be read, so Configuration holds a new install's settings";

/// The snapshot was taken: once per PC, the first start of a build with
/// project settings, or the first older project opened on a new PC.
pub fn snapshot_taken(path: &Path, taken_at: &str, elapsed_ms: u128) -> String {
    format!(
        "📁 **Settings** — took the snapshot of Configuration that older projects start from: {} (taken {taken_at}, {elapsed_ms} ms)",
        path.display()
    )
}

/// An unreadable snapshot, moved aside before a new one is taken.
pub fn snapshot_damaged(path: &Path, moved_to: &Path, reason: impl Display) -> String {
    format!(
        "⚠️ **Settings** — the snapshot older projects start from, {}, could not be read ({reason}): moved to {} and taken again from Configuration",
        path.display(),
        moved_to.display()
    )
}

pub fn snapshot_not_written(path: &Path, err: impl Display) -> String {
    format!(
        "Could not save the settings snapshot older projects start from at {}: {err}",
        path.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_lines_keep_their_wording() {
        assert_eq!(SAVED, "[settings] saved");
        assert_eq!(
            players_table_not_written("x"),
            "⚠️ **Players** — x. The game keeps the table it last read."
        );
        assert_eq!(
            game_folder_fell_back("bad", "dod"),
            "⚠️ **Settings** — bad. Using `dod` until it is changed in Configuration → Paths (#402)."
        );
        assert_eq!(
            project_switched("a", "b"),
            "📁 **Project** — switched a to b"
        );
        assert_eq!(
            hlae_ffmpeg_linked(Path::new("ffmpeg.ini"), Path::new("ffmpeg.exe")),
            "[hlae-ffmpeg] wrote ffmpeg.ini pointing at ffmpeg.exe — HLAE can now spawn FFmpeg for `mirv_movie_ffmpeg`."
        );
    }

    #[test]
    fn the_moved_data_folder_line_names_what_stayed_and_what_failed() {
        let mut migration = AppDataMigration {
            moved: vec!["settings.json".to_string()],
            ..Default::default()
        };
        assert_eq!(
            appdata_moved(&migration),
            r"📁 **Settings** — moved 1 item from %APPDATA%\dod-tools to %APPDATA%\dod-studio (#257)"
        );
        migration.skipped.push("logs/a.md".to_string());
        migration
            .failed
            .push(("b".to_string(), "in use".to_string()));
        assert_eq!(
            appdata_moved(&migration),
            r#"📁 **Settings** — moved 1 item from %APPDATA%\dod-tools to %APPDATA%\dod-studio; left 1 already present at the destination; FAILED to move [("b", "in use")] (#257)"#
        );
    }
}
