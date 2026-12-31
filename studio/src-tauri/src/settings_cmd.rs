//! The settings commands (#1174): what the frontend reads and saves of
//! `settings.json`, and the built-in command profiles listed beside the
//! user's own. The manager and the file format live in `settings_manager.rs`.

use crate::builtin_profiles;
use crate::messages;
use crate::players_tab;
use crate::render_manager;
use crate::settings_manager::{self, AppSettings, SettingsManager};
use lock_recover::lock_or_recover;
use std::sync::Arc;

#[tauri::command]
pub async fn get_settings(state: tauri::State<'_, SettingsManager>) -> Result<AppSettings, String> {
    let inner_arc = Arc::clone(&state.inner);
    messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let guard = lock_or_recover(&inner_arc);
        Ok(guard.clone())
    }))
    .await
}

/// Whether Studio still has to give the hints notice (#1819):
/// `ds_hud_hide_hints` is `ds_hud_hide_mg_hint`, and a demo's hint box
/// follows `_ah` only with `ds_hud_hints_follow_ah 1`. True once: this clears
/// the notice once the save worked.
/// Asked as Studio starts (`hints_notice.js`), and again on the Commands tab
/// when that failed.
#[tauri::command(async)]
pub fn take_hints_follow_ah_notice(
    state: tauri::State<'_, SettingsManager>,
) -> Result<bool, String> {
    use crate::settings_migrations::HINTS_LISTS_HELD_OLD_NAME;
    use std::sync::atomic::Ordering;
    let mut settings = lock_or_recover(&state.inner);
    if !settings.hints_follow_ah_notice {
        return Ok(false);
    }
    settings.hints_follow_ah_notice = false;
    if let Err(err) = settings.save() {
        settings.hints_follow_ah_notice = true;
        return Err(err);
    }
    native::log_markdown(if HINTS_LISTS_HELD_OLD_NAME.load(Ordering::Relaxed) {
        messages::settings::HINTS_FOLLOW_AH_LISTS_RENAMED
    } else {
        messages::settings::HINTS_FOLLOW_AH
    });
    Ok(true)
}

/// The settings values this build couldn't read, as paths into the settings
/// file (#1623). They show their defaults and are kept in the file until
/// changed; the window remembers which it has told the player about (#1706).
#[tauri::command(async)]
pub fn unread_settings_paths(state: tauri::State<'_, SettingsManager>) -> Vec<String> {
    let settings = lock_or_recover(&state.inner);
    settings
        .kept
        .unread_paths()
        .into_iter()
        .map(String::from)
        .collect()
}

/// True the first time it is asked when the settings file couldn't be read
/// and Studio started with `defaults_for_existing_install` (#1820); false after.
#[tauri::command(async)]
pub fn take_settings_reset_notice(state: tauri::State<'_, SettingsManager>) -> bool {
    lock_or_recover(&state.inner).kept.take_reset_notice()
}

#[tauri::command]
pub async fn save_settings(
    state: tauri::State<'_, SettingsManager>,
    render: tauri::State<'_, render_manager::RenderManager>,
    settings: AppSettings,
) -> Result<(), String> {
    let inner_arc = Arc::clone(&state.inner);
    // A running render batch takes the new export folders for the renders it
    // starts next (#1430). Handed over under the settings lock, so two saves
    // close together can't leave it the older list.
    let export_dirs = render.export_dirs();
    // "Resumable renders" (#1451) and "Colours" (#2128) reach a running
    // batch's next renders the same way.
    let resumable = render.resumable();
    let colours = render.colours();
    // The FFmpeg path reaches the batch's retries and next renders (#1658).
    let ffmpeg = render.ffmpeg();
    // So does "Max Concurrent Renders", which a running batch follows.
    let renders_at_once = render.renders_at_once();
    messages::flatten_spawn_blocking(tokio::task::spawn_blocking(move || {
        let mut settings = settings;
        let mut guard = lock_or_recover(&inner_arc);
        // Under the lock like the export folders, so two saves close together
        // leave renders on the value the file holds, with nothing slow before
        // the lock (a stat of a path on a dead share took 21 s and let an older
        // save land last, #1689); before anything that can refuse the save,
        // since the form already shows this path and the queue reads it.
        if ffmpeg.saved(&settings.ffmpeg_path) {
            native::log_markdown(&messages::render::ffmpeg_setting_changed(
                settings.ffmpeg_path.as_deref(),
            ));
        }
        if let Some(now) = renders_at_once.saved(settings.render_max_concurrent) {
            native::log_markdown(&messages::render::renders_at_once_changed(now));
        }
        // Refused before anything is written: a game folder that is a path
        // would put the launch and every file Studio writes somewhere other
        // than beside hl.exe (#402).
        native::shared::paths::validate_game_folder(&settings.game_folder)?;
        // The frontend doesn't carry this field; the loaded value stands, or a
        // migration would run again at every start.
        settings.settings_migrations = guard.settings_migrations.max(settings.settings_migrations);
        settings.pov_own_spray_notice = guard.pov_own_spray_notice;
        settings.hints_follow_ah_notice = guard.hints_follow_ah_notice;
        settings.snapshot_waits_for_project = guard.snapshot_waits_for_project;
        // The id the frontend made for a new PC is kept apart too (#1530).
        if settings.pc_id != guard.pc_id {
            settings.pc_id =
                crate::pc_id::keep_in(&native::shared::paths::get_appdata_dir(), &settings.pc_id);
        }
        // Nor what this build can't read of the file, which the save puts
        // back (#1580).
        settings.kept = guard.kept.clone();
        settings.pinned_folders_reviewed |= settings_manager::pinned_review_done_on_disk();
        settings.save()?;
        settings_manager::apply_game_folder(&settings);
        settings_manager::apply_windows_drive_keep_free(&settings);
        export_dirs.saved(&settings.render_export_dirs);
        if resumable.saved(settings.render_resumable) {
            native::log_markdown(&messages::render::resumable_turned(
                settings.render_resumable,
            ));
        }
        if let Some(now) = colours.saved(&settings.render_colours) {
            native::log_markdown(&messages::render::colours_changed(now));
        }
        players_tab::mirror_table(&settings);
        *guard = settings;
        native::log_markdown(messages::settings::SAVED);
        Ok(())
    }))
    .await
}

/// The built-in command profiles (#911), which the Commands tab lists locked
/// beside the user's own. Never saved: every update replaces them.
#[tauri::command]
pub fn builtin_command_profiles() -> Vec<settings_manager::CommandProfile> {
    builtin_profiles::builtin_command_profiles()
}
