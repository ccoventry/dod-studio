mod activity_log_cmd;
mod after_damage_cmd;
mod analyzer_cmd;
mod audit_cmd;
mod audit_manager;
mod auditor_build;
mod auditor_capture;
mod auditor_folder;
mod batch_catch_up;
mod batch_close;
mod batch_copies;
mod batch_eta;
mod batch_marks;
mod batch_owner;
mod batch_project;
mod blender_manager;
mod builtin_profiles;
mod capture_batch_cmd;
mod capture_batch_end;
mod capture_guards;
mod capture_history_manager;
mod capture_manager;
mod capture_room_manager;
mod capture_room_partial;
mod catch_up_drives;
mod catch_up_forget;
mod catch_up_takes;
mod changed_demos;
mod clip_relink_manager;
mod clip_tally;
mod clip_verdicts;
mod combine_manager;
mod config_checks_cmd;
mod copy_progress;
mod crash_maps_manager;
mod crash_notice_cmd;
mod damaged_demo_notices;
mod dem_open_with;
mod demo_cache_cmd;
mod demo_preview;
mod demo_rename_manager;
mod demo_repair_manager;
mod demo_split_manager;
mod dir_browser;
mod download_cancel;
mod download_progress;
mod drop_paths;
mod executable_paths_cmd;
mod export_space_cmd;
mod file_replace;
#[cfg(windows)]
mod form_history;
mod game_folder;
mod game_process_manager;
mod game_sizes_cmd;
mod hand_over;
mod hd_manager;
mod hlae_release_cmd;
mod hook_batch;
mod hook_dll_list;
mod installs_manager;
mod known_demos_cmd;
mod launch_error_boxes;
mod local_copies_manager;
mod manifest_file;
mod map_builds_manager;
mod map_manager;
mod map_wads_manager;
mod match_group_cmd;
mod menu_scale_manager;
mod messages;
mod movie_copy_manager;
mod no_video_takes;
mod obs_manager;
mod obs_test_manager;
mod open_files;
mod overview_manager;
mod packet_limit_manager;
mod panic_log;
mod patched_route;
mod pick_paths;
#[cfg(windows)]
mod pipe_security;
mod play_video;
mod player_index_cmd;
mod player_search_cmd;
mod players_tab;
mod preview_in_place;
mod project_convert;
mod project_session_cmd;
mod protocol47_convert_manager;
mod protocol48_demos;
mod render_custom_args_log;
mod render_export_dirs;
mod render_live_colours;
mod render_live_ffmpeg;
mod render_live_resumable;
mod render_log_stats;
mod render_manager;
mod report_cmd;
mod report_send_cmd;
mod review_copies;
mod review_library;
mod review_manager;
mod salvaged_obs_takes;
mod scan_cmd;
mod scan_copies;
mod scan_events;
mod scan_known;
mod scan_manager;
mod setting_values_cmd;
mod settings_backup;
mod settings_cmd;
mod settings_keep;
mod settings_load;
mod settings_manager;
mod settings_migrations;
mod stop_after_clip;
mod take_checks_manager;
mod take_cleanup_manager;
mod take_delete_manager;
mod take_delete_turn;
mod take_leaving;
mod take_preview_manager;
mod take_readers;
mod take_tidy_manager;
mod takes_recording;
mod test_capture;
mod trimmed_demos;
mod unreached_clips;
mod update_leftovers;
mod updater_manager;
mod vegas_manager;
mod watch_in_game;
mod wrong_size_takes;

/// Helpers this crate's own tests share. See `Scratch` on why a temporary
/// directory needs a guard rather than a trailing `remove_dir_all` (#253).
#[cfg(test)]
mod test_support;

use audit_manager::AuditManager;
use capture_manager::{CaptureManager, read_cfg_commands};
use demo_preview::{launch_demo_preview, preview_hook_dll_missing, send_preview_to_running_game};
use game_process_manager::{
    check_engine_processes, kill_engine_processes, launch_standalone_game, start_steam, steam_state,
};
use obs_manager::launch_obs;
use render_manager::{
    RenderManager, cancel_queued_render_jobs, cancel_render_job, cancel_render_jobs,
    check_render_autosave, clear_render_queue, discard_render_autosave, get_export_pool_free_gb,
    get_render_jobs, get_render_required_estimate_gb, queue_render_batch, recover_render_batch,
    remove_render_job, remove_render_jobs, reset_render_job, reset_render_jobs,
    set_render_job_codec, start_queued_render,
};
use scan_cmd::ScanManager;
use settings_manager::SettingsManager;

// ── App entry point ────────────────────────────────────────────────────────────

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // First, so a panic anywhere below leaves a line in the activity log.
    panic_log::install();

    // A project or demo Windows asked this copy to open (#528). When this
    // exe is already running, that copy opens it instead and this one exits
    // before anything else starts.
    let launch_files = open_files::openable_paths(
        std::env::args_os(),
        &std::env::current_dir().unwrap_or_default(),
    );
    // The pipe is taken, or the files handed over, before anything else
    // starts: copies started together (one per file Explorer opens) then end
    // up in one window (#2051).
    let pending_open_files = open_files::PendingOpenFiles::new(&launch_files);
    let opened_beside = open_files::OpenedBeside::default();
    #[cfg(windows)]
    let open_files_app = match open_files::own_pipe_name()
        .map(|pipe| open_files::claim_or_forward(&pipe, &launch_files))
    {
        Some(open_files::Launch::Forwarded) => return,
        Some(open_files::Launch::Serving(server) | open_files::Launch::Alone(server)) => {
            Some(server.serve_into(pending_open_files.clone()))
        }
        Some(open_files::Launch::Beside(server)) => {
            opened_beside.set();
            Some(server.serve_into(pending_open_files.clone()))
        }
        None => None,
    };

    // Before the builder, not in `.setup()`: `SettingsManager::new()` below is
    // a `.manage(..)` argument, so it is constructed -- and reads settings.json
    // -- before any setup hook runs. Migrating after that would read the new,
    // empty location and hand the user a default config.
    let migration = native::shared::paths::migrate_legacy_appdata_dir();
    if migration.did_something() {
        native::log_markdown(&messages::settings::appdata_moved(&migration));
    }

    // The render manager starts from the export folders settings.json has,
    // so the first save of some other setting isn't taken for a change of
    // them by a running batch (#1430).
    let settings_manager = SettingsManager::new();
    let render_manager = RenderManager::new();
    {
        let loaded = lock_recover::lock_or_recover(&settings_manager.inner);
        render_manager
            .export_dirs()
            .saved(&loaded.render_export_dirs);
        // As loaded, not a change: nothing to log.
        render_manager.resumable().saved(loaded.render_resumable);
        render_manager.colours().saved(&loaded.render_colours);
        render_manager.ffmpeg().saved(&loaded.ffmpeg_path);
        render_manager
            .renders_at_once()
            .saved(loaded.render_max_concurrent);
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(CaptureManager::new())
        .manage(render_manager)
        .manage(take_preview_manager::TakePreviewManager::default())
        .manage(take_checks_manager::TakeChecksManager::default())
        .manage(take_readers::TakeReaders::default())
        .manage(ScanManager::default())
        .manage(settings_manager)
        .manage(AuditManager::default())
        .manage(demo_split_manager::DemoSplitManager::default())
        .manage(demo_repair_manager::DemoRepairManager::default())
        .manage(after_damage_cmd::AfterDamageTries::default())
        .manage(protocol47_convert_manager::Protocol47ConvertManager::default())
        .manage(movie_copy_manager::MovieCopyManager::default())
        .manage(local_copies_manager::LocalCopiesManager::default())
        .manage(combine_manager::CombineManager::default())
        .manage(obs_test_manager::ObsTestManager::default())
        .manage(demo_rename_manager::DemoRenameManager::default())
        .manage(match_group_cmd::MatchGroupManager::default())
        .manage(hd_manager::HdManager::default())
        .manage(blender_manager::BlenderManager::default())
        .manage(updater_manager::UpdaterState::default())
        .manage(pending_open_files)
        .manage(opened_beside)
        .setup(move |app| {
            // Dev/debug builds find the repo-root `localizations/` folder via
            // analysis::translate_key's own walk-up-from-exe search, since the
            // exe runs from inside the source tree. A packaged install runs from
            // e.g. Program Files, nowhere near that folder — its `resources`
            // directory (populated by tauri.conf.json's `bundle.resources`) is
            // the only place weapon-name strings can come from there.
            use tauri::Manager;
            if let Ok(resource_dir) = app.path().resource_dir() {
                analysis::add_localization_search_path(resource_dir.join("localizations"));
            }
            // The game's Highlights tab asks Studio to analyse a demo too big
            // for the game's own memory (#565).
            #[cfg(windows)]
            native::sys::analysis_server::start();
            // A game started before Studio closed and opened again: a report's
            // console log ends where that game does (#2147).
            std::thread::spawn(native::problem_report::console_log::resume_watch);
            // Hook DLL copies an earlier run left, which nothing else would
            // remove until the next game launch (#1146).
            #[cfg(windows)]
            {
                let settings = app.state::<SettingsManager>().inner.clone();
                std::thread::spawn(move || {
                    let configured = settings
                        .lock()
                        .ok()
                        .and_then(|s| s.goldsrc_hooks_dll_path.clone())
                        .map(std::path::PathBuf::from);
                    native::sys::hook_copy::clean_at_start(configured.as_deref());
                });
            }
            // Map builds an earlier run left in place, once no game runs
            // (#1547).
            {
                let settings = app.state::<SettingsManager>().inner.clone();
                std::thread::spawn(move || {
                    let game_path = settings.lock().ok().map(|s| s.hl_path.clone());
                    map_builds_manager::clean_leftovers_at_start(game_path);
                });
            }
            // The folders earlier in-app updates unpacked into the temp
            // folder, which the updater keeps for its installer (#1595).
            update_leftovers::clean_at_start(app.package_info().name.clone());
            // What older versions' window saved of typed text (#2459).
            #[cfg(windows)]
            form_history::clear_at_start(app.handle());
            // A protocol-47 convert or Undo an earlier run left half done
            // (#1553).
            protocol47_convert_manager::put_right_at_start(app.handle());
            // ...and its Review tab to review the demo it has loaded (#1142).
            review_manager::serve_game_requests(app.handle().clone());
            review_manager::serve_waiting_answers(app.handle().clone());
            // A review sent before a restart keeps its copies (converted and
            // trimmed) while a game still runs (#1549, #207).
            review_copies::keep_earlier_review();
            // ...and to say a demo it plays is damaged, for a toast with
            // Repair (#1373).
            damaged_demo_notices::serve_damage_notices(app.handle().clone());
            // Files a later double-click hands this copy (#528) are queued
            // from the start; from here on the page is told too and the
            // window comes to the front.
            #[cfg(windows)]
            if let Some(slot) = &open_files_app {
                // Only this setup fills it, once.
                let _ = slot.set(app.handle().clone());
            }
            Ok(())
        })
        .invoke_handler(auditor_build::without_auditor(tauri::generate_handler![
            demo_cache_cmd::cache_demos,
            drop_paths::sort_dropped_paths,
            demo_cache_cmd::cancel_demo_cache,
            player_search_cmd::find_demos_by_player,
            player_search_cmd::cancel_player_search,
            known_demos_cmd::other_demo_copies,
            known_demos_cmd::match_demos_of,
            activity_log_cmd::log_frontend_event,
            activity_log_cmd::get_activity_log_path,
            executable_paths_cmd::validate_paths,
            executable_paths_cmd::check_hlae_ffmpeg,
            executable_paths_cmd::diagnose_executable_paths,
            settings_manager::list_game_folders,
            settings_manager::game_folder_language_file,
            movie_copy_manager::movie_copy_plan,
            movie_copy_manager::start_movie_copy,
            movie_copy_manager::cancel_movie_copy,
            local_copies_manager::demos_on_google_drive,
            local_copies_manager::local_copy_room,
            local_copies_manager::start_local_copies,
            local_copies_manager::cancel_local_copies,
            players_tab::list_logo_pngs,
            players_tab::list_crosshair_sprites,
            players_tab::crosshair_sprite_image,
            players_tab::add_crosshair_file,
            players_tab::set_player_overrides,
            players_tab::take_pov_own_spray_notice,
            settings_cmd::take_hints_follow_ah_notice,
            executable_paths_cmd::link_hlae_ffmpeg,
            render_live_ffmpeg::render_ffmpeg_found,
            analyzer_cmd::analyze_demo_full,
            analyzer_cmd::get_weapon_display_names,
            analyzer_cmd::load_map_overview,
            capture_batch_cmd::start_capture_batch,
            launch_demo_preview,
            preview_hook_dll_missing,
            obs_manager::obs_test_connection,
            obs_manager::obs_check_orphan,
            obs_manager::obs_recover_orphan,
            obs_test_manager::obs_test_clip,
            obs_test_manager::obs_test_watch_start,
            obs_test_manager::obs_test_analyze,
            obs_test_manager::obs_test_cancel,
            obs_test_manager::obs_test_delete_take,
            watch_in_game::watch_in_game,
            watch_in_game::watch_hook_dll_missing,
            launch_obs,
            launch_standalone_game,
            read_cfg_commands,
            check_engine_processes,
            batch_catch_up::catch_up_unwatched_batches,
            batch_catch_up::check_waiting_clips,
            catch_up_forget::forget_waiting_clips,
            batch_project::set_batch_project,
            batch_marks::batch_marks_saved,
            batch_marks::unsaved_batch_marks,
            batch_close::wait_for_batch_start,
            kill_engine_processes,
            game_process_manager::check_running_game,
            game_process_manager::running_game_for_batch,
            game_process_manager::close_running_game,
            steam_state,
            start_steam,
            send_preview_to_running_game,
            review_manager::review_hook_dll_missing,
            review_manager::start_highlight_review,
            review_manager::stop_highlight_review,
            review_manager::game_review_progress,
            review_manager::game_review_finished,
            review_library::review_library_get,
            review_library::review_library_all,
            review_library::review_library_update,
            capture_batch_cmd::cancel_capture_batch,
            stop_after_clip::stop_batch_after_clip,
            scan_cmd::scan_directory,
            scan_cmd::estimate_rescan,
            scan_cmd::cancel_scan,
            export_space_cmd::calculate_export_pool_space,
            export_space_cmd::capture_pool_room,
            export_space_cmd::capture_folder_drives,
            export_space_cmd::diagnose_capture_output_paths,
            game_sizes_cmd::game_sizes,
            queue_render_batch,
            start_queued_render,
            cancel_render_job,
            reset_render_job,
            remove_render_job,
            cancel_render_jobs,
            cancel_queued_render_jobs,
            reset_render_jobs,
            remove_render_jobs,
            clear_render_queue,
            capture_history_manager::take_capture_states,
            capture_history_manager::locate_rendered_videos,
            play_video::play_video,
            clip_relink_manager::relink_rendered_clips,
            clip_relink_manager::cancel_relink_rendered_clips,
            take_delete_manager::measure_take_folders,
            take_delete_manager::delete_take_folders,
            take_tidy_manager::find_json_only_take_folders,
            take_tidy_manager::tidy_json_only_take_folders,
            take_tidy_manager::cancel_take_tidy_look,
            take_preview_manager::take_preview_thumb,
            take_preview_manager::take_preview_sheet,
            take_preview_manager::cancel_take_previews,
            take_checks_manager::take_checks,
            take_checks_manager::cancel_take_checks,
            set_render_job_codec,
            get_export_pool_free_gb,
            get_render_required_estimate_gb,
            check_render_autosave,
            discard_render_autosave,
            recover_render_batch,
            get_render_jobs,
            settings_cmd::get_settings,
            settings_cmd::save_settings,
            settings_cmd::unread_settings_paths,
            settings_cmd::take_settings_reset_notice,
            settings_cmd::builtin_command_profiles,
            project_session_cmd::save_project_session,
            project_session_cmd::load_project_session,
            project_session_cmd::files_exist,
            player_index_cmd::index_demo_players,
            player_index_cmd::lookup_demo_players,
            project_session_cmd::default_projects_dir,
            project_session_cmd::locate_missing_demos,
            project_session_cmd::match_demo_files,
            project_session_cmd::follow_relocated_demos,
            project_session_cmd::changed_demos,
            scan_cmd::system_memory_bytes,
            audit_cmd::run_demo_audit,
            demo_split_manager::find_multi_map_demos_cmd,
            demo_split_manager::cancel_multi_map_scan,
            demo_split_manager::demo_map_segments,
            demo_split_manager::split_demo_maps,
            demo_split_manager::cancel_demo_split,
            demo_split_manager::split_demo_auto,
            demo_repair_manager::find_damaged_demos_cmd,
            demo_repair_manager::cancel_damaged_scan,
            demo_repair_manager::repair_demo_cmd,
            demo_repair_manager::cancel_demo_repair,
            demo_repair_manager::demo_repairable,
            demo_repair_manager::demos_without_directory,
            after_damage_cmd::highlights_after_damage,
            after_damage_cmd::cancel_highlights_after_damage,
            protocol47_convert_manager::find_protocol47_demos_cmd,
            protocol47_convert_manager::cancel_protocol47_scan,
            protocol47_convert_manager::cancel_protocol47_run,
            protocol47_convert_manager::forget_protocol47_convert_cmd,
            protocol47_convert_manager::convert_protocol47_demos_cmd,
            protocol47_convert_manager::undo_protocol47_convert_cmd,
            protocol47_convert_manager::protocol47_undoable_cmd,
            protocol47_convert_manager::take_protocol47_recovery_cmd,
            demo_split_manager::demo_split_status,
            audit_cmd::delete_audit_files,
            audit_cmd::list_fixed_drives,
            audit_cmd::cancel_audit,
            crash_maps_manager::crash_map_warnings,
            report_cmd::report_files,
            report_cmd::report_check_files,
            report_cmd::report_versions,
            report_cmd::save_problem_report,
            report_send_cmd::prepare_report,
            report_send_cmd::discard_ready_report,
            report_send_cmd::send_ready_report,
            report_send_cmd::send_waiting_report,
            report_send_cmd::waiting_reports,
            report_send_cmd::delete_waiting_report,
            report_send_cmd::send_waiting_reports,
            crash_notice_cmd::crash_notices,
            crash_notice_cmd::dismiss_crash_notice,
            crash_notice_cmd::set_crash_prompt,
            packet_limit_manager::engine_packet_entity_limit,
            menu_scale_manager::menu_scale_status,
            menu_scale_manager::set_menu_scale,
            installs_manager::find_installs,
            installs_manager::check_engine_build,
            combine_manager::combine_plan,
            combine_manager::combine_clips,
            combine_manager::combine_cancel,
            demo_rename_manager::demo_rename_list,
            demo_rename_manager::demo_rename_cancel,
            demo_rename_manager::demo_rename_apply,
            demo_rename_manager::demo_rename_undo,
            demo_rename_manager::demo_rename_undoable,
            match_group_cmd::queue_match_groups,
            match_group_cmd::queue_match_groups_cancel,
            audit_cmd::reveal_in_explorer,
            audit_cmd::open_recycle_bin,
            dir_browser::browse_directory,
            dir_browser::read_demo_heads,
            dir_browser::default_browse_dir,
            pick_paths::pick_path_states,
            pick_paths::pick_user_folders,
            pick_paths::file_dialog_shown,
            dir_browser::count_demo_files_in_folder,
            dir_browser::scan_demo_folders,
            map_manager::check_demo_maps,
            map_wads_manager::demo_missing_wads,
            map_wads_manager::fetch_missing_wads,
            map_wads_manager::cancel_wad_download,
            map_manager::download_map,
            map_manager::cancel_map_download,
            map_builds_manager::add_map_build,
            map_builds_manager::plan_map_builds,
            map_builds_manager::open_game_map_warnings,
            config_checks_cmd::scan_game_configs,
            config_checks_cmd::roll_floors,
            setting_values_cmd::setting_values,
            hd_manager::hd_status,
            hd_manager::hd_setup_tools,
            hd_manager::hd_cancel,
            hd_manager::hd_build,
            hd_manager::hd_set_python,
            hd_manager::hd_set_upscaler,
            overview_manager::overview_installs,
            overview_manager::overview_maps,
            overview_manager::overview_scene,
            overview_manager::overview_load_edits,
            overview_manager::overview_save_edits,
            overview_manager::overview_reset_edits,
            overview_manager::overview_export,
            overview_manager::overview_export_hd,
            overview_manager::overview_flag_icons,
            overview_manager::overview_screen_height,
            hd_manager::hd_misses,
            hd_manager::hd_save_style,
            hd_manager::hd_remove_style,
            hd_manager::hd_save_map_list,
            hd_manager::hd_world_coverage,
            hd_manager::hd_preview,
            blender_manager::blender_status,
            blender_manager::blender_set_exe,
            blender_manager::blender_run,
            blender_manager::blender_cancel,
            vegas_manager::vegas_install_script,
            updater_manager::check_for_update,
            hlae_release_cmd::look_for_newer_hlae,
            hlae_release_cmd::newer_hlae,
            updater_manager::download_update,
            updater_manager::install_update,
            updater_manager::restart_app,
            updater_manager::release_history,
            updater_manager::is_debug_build,
            updater_manager::local_git_branch,
            updater_manager::hook_dll_override_allowed,
            auditor_build::demo_auditor_allowed,
            capture_guards::capture_hook_dll_missing,
            hook_dll_list::list_hook_dlls,
            open_files::take_open_files,
            open_files::take_opened_beside,
            open_files::stop_taking_open_files,
            open_files::take_open_files_again,
            dem_open_with::dem_open_with_status,
            dem_open_with::set_dem_open_with,
            project_convert::project_convert_offer,
            project_convert::convert_project_file,
        ]))
        .build(tauri::generate_context!());
    // A release build has no console, so a panic here would leave no trace:
    // the activity log is the one place a user can see why Studio closed.
    // This covers `Builder::build` failing (event loop, plugin, menu, tray);
    // the windows are created later, inside `app.run()`.
    let app = match app {
        Ok(app) => app,
        Err(err) => {
            native::log_markdown(&messages::studio_start_failed(&err));
            std::process::exit(1);
        }
    };
    app.run(|_app, event| {
        // Every FFmpeg Studio starts (renders, combines, take checks, the
        // OBS benchmark) ends with Studio's process anyway (their job
        // object, #1496); this ends them first and removes the unfinished
        // renders and combines they were writing (#1439).
        if let tauri::RunEvent::Exit = event {
            native::hlcr::renderer::stop_renders_for_exit();
            // Map builds in place for a game that has closed come out now;
            // with a game running they stay for the next start (#1547).
            native::maps::build_placement::release_at_exit();
        }
    });
}
