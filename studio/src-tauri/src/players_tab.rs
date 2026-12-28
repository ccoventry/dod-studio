//! Configuration > Players (#428): the backend of the tab. Mirrors the table
//! for the hook DLL, lists the PNGs and sprites the dropdowns offer, decodes
//! a sprite for the tile picker, and tells running games the "Use in the
//! game" box (`ds_player_overrides`).

use lock_recover::lock_or_recover;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use native::player_overrides::{self, PlayerTable, SpriteImage, cvar_line};
use native::sys::game_remote::{Sent, send_console_commands};

use crate::settings_manager::{AppSettings, SettingsManager};

/// How long a game Studio just started gets to open its command pipe before
/// the box's value is sent (the batch's own `GameHandoff` waits as long).
const PIPE_WAIT: Duration = Duration::from_secs(120);
/// Between two looks for the pipe: only watching a process come up.
const PIPE_POLL: Duration = Duration::from_millis(500);

/// Writes the Players table where the hook DLL reads it, when its text
/// changed. A failure is said in the activity log rather than failing the
/// save: the rest of the settings are already written, and the hook keeps
/// its last copy.
pub fn mirror_table(settings: &AppSettings) {
    mirror_table_to(&player_overrides::table_path(), &settings.players);
}

/// [`mirror_table`] for the table file at `path`, so a test can give it one.
fn mirror_table_to(path: &Path, players: &PlayerTable) {
    let Some(text) = player_overrides::changed_table_text(path, players) else {
        return;
    };
    // Replaced whole: the hook rereads the table when its modified time
    // moves, and a write in place could let it read half of it (#2169).
    if let Err(e) = crate::file_replace::replace_file(path, &text) {
        native::log_markdown(&crate::messages::settings::players_table_not_written(e));
    }
}

/// `<hl.exe's folder>\<game folder>`, or `None` when either can't be used.
fn game_dir(game_path: &str, game_folder: &str) -> Option<PathBuf> {
    let folder = if game_folder.trim().is_empty() {
        native::shared::paths::DEFAULT_GAME_FOLDER
    } else {
        game_folder.trim()
    };
    native::shared::paths::validate_game_folder(folder).ok()?;
    Some(Path::new(game_path).parent()?.join(folder))
}

/// The PNGs in the game install's `logos` folder, for the spray column.
/// Empty with no `hl.exe` set or no such folder.
#[tauri::command(async)]
pub fn list_logo_pngs(game_path: String, game_folder: String) -> Vec<String> {
    game_dir(&game_path, &game_folder)
        .map(|dir| player_overrides::list_logo_pngs(&dir))
        .unwrap_or_default()
}

/// The sprites in the game install's `sprites` folders (the addon folder's
/// and the game folder's), for the crosshair column.
#[tauri::command(async)]
pub fn list_crosshair_sprites(game_path: String, game_folder: String) -> Vec<String> {
    game_dir(&game_path, &game_folder)
        .map(|dir| player_overrides::list_sprites(&dir))
        .unwrap_or_default()
}

/// One sprite's first frame, decoded for the tile picker's preview.
#[tauri::command(async)]
pub fn crosshair_sprite_image(
    game_path: String,
    game_folder: String,
    sprite: String,
) -> Result<SpriteImage, String> {
    if !player_overrides::is_sprite_name(&sprite) {
        return Err(crate::messages::not_a_sprite_file_name(&sprite));
    }
    let dir = game_dir(&game_path, &game_folder)
        .ok_or_else(crate::messages::game_setup::set_the_executable_and_folder_first)?;
    player_overrides::sprite_image(&player_overrides::sprite_path(&dir, sprite.trim()))
}

/// "Add a crosshair file…" (#842): copies the sprite in `source` (a `.spr`, or
/// the `.zip` the crosshair creator downloads) into the install's
/// `<game>_addon\sprites\` as `customxhair-<name>.spr`, and returns that file
/// name for the picker.
#[tauri::command(async)]
pub fn add_crosshair_file(
    game_path: String,
    game_folder: String,
    source: String,
    name: String,
) -> Result<String, String> {
    let dir = game_dir(&game_path, &game_folder)
        .ok_or_else(crate::messages::game_setup::set_the_executable_and_folder_first)?;
    native::crosshair_import::import_crosshair(&dir, Path::new(&source), &name)
        .map_err(|e| e.to_string())
}

/// Sends the box's value to every running game that takes commands, and
/// says how many did. A game not started by Studio has no pipe and is left
/// alone; the next launch, review or batch sends it again.
#[tauri::command(async)]
pub fn set_player_overrides(on: bool) -> usize {
    let line = [cvar_line(on)];
    native::sys::process::game_pids()
        .into_iter()
        .filter(|&pid| matches!(send_console_commands(pid, &line), Ok(Sent::Delivered)))
        .count()
}

/// Whether migration 3 changed the POV fallback and Studio hasn't said so
/// yet (#1322). True once: this clears the notice and saves that.
#[tauri::command(async)]
pub fn take_pov_own_spray_notice(state: tauri::State<'_, SettingsManager>) -> Result<bool, String> {
    let mut settings = lock_or_recover(&state.inner);
    if !std::mem::take(&mut settings.pov_own_spray_notice) {
        return Ok(false);
    }
    native::log_markdown(crate::messages::settings::POV_OWN_SPRAY_RETIRED);
    settings.save()?;
    Ok(true)
}

/// After Launch Game: sends the box's value once the new game opens its
/// pipe, on a thread of its own so the launch returns at once. Gives up
/// after [`PIPE_WAIT`] (a game without the hook DLL never opens one).
pub fn send_when_listening(on: bool) {
    std::thread::spawn(move || {
        let line = [cvar_line(on)];
        let started = Instant::now();
        while started.elapsed() < PIPE_WAIT {
            for pid in native::sys::process::game_pids() {
                if matches!(send_console_commands(pid, &line), Ok(Sent::Delivered)) {
                    return;
                }
            }
            std::thread::sleep(PIPE_POLL);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;
    use native::player_overrides::{PlayerRow, table_text};

    fn one_player() -> PlayerTable {
        PlayerTable {
            players: vec![PlayerRow {
                name: "Brain".into(),
                png: "brain.png".into(),
                ..PlayerRow::default()
            }],
            ..PlayerTable::default()
        }
    }

    /// The table goes in whole through the temp-file-and-rename helper,
    /// which leaves no `.tmp` beside it (#2169).
    #[test]
    fn a_changed_table_is_written_with_nothing_left_beside_it() {
        let dir = Scratch::new("players_tab_write");
        let path = dir.path().join("goldsrc_hooks_players.txt");
        mirror_table_to(&path, &one_player());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            table_text(&one_player())
        );
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["goldsrc_hooks_players.txt"]);
    }

    /// The hook rereads the table when its modified time moves, so an
    /// unchanged table is left as it is.
    #[test]
    fn an_unchanged_table_is_not_rewritten() {
        let dir = Scratch::new("players_tab_unchanged");
        let path = dir.path().join("goldsrc_hooks_players.txt");
        mirror_table_to(&path, &one_player());
        let long_ago = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
        mirror_table_to(&path, &one_player());
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            long_ago
        );
    }
}
