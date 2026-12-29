// work_commands.js
// Which backend commands are work that ending Studio would cut short. Every
// command lib.rs registers is in exactly one of the two lists here, and
// work_commands.test.js fails when one is in neither: a new command can't ship
// without someone deciding whether closing, installing an update and restarting
// ask about it. running_work.js follows the asked ones as they run, and
// quit_question.js asks.

/** How a kind of work ends once the user says Studio may go. */
export const ENDS = Object.freeze({
  // Studio stops it (its cancel, or the feature's own stop) and waits.
  STOPPED: 'stopped',
  // Nothing stops it, or stopping it half way would be worse: Studio waits
  // for what is under way to finish.
  FINISHED: 'finished',
  // It ends with Studio, with nothing to wait for.
  LEFT: 'left',
  // Not running: something typed that only its own Save button keeps.
  UNSAVED: 'unsaved',
});

/** Every kind of work Studio asks about, in the order the question lists them.
 *  The words are STRINGS.QUIT.WORK's, under the same names. */
export const WORK_KINDS = Object.freeze({
  captureStart: ENDS.LEFT,
  takeCheck: ENDS.FINISHED,
  catchUp: ENDS.FINISHED,
  review: ENDS.STOPPED,
  gameLaunch: ENDS.LEFT,
  obsTest: ENDS.STOPPED,
  obsRecover: ENDS.FINISHED,
  render: ENDS.LEFT,
  finish: ENDS.LEFT,
  combine: ENDS.STOPPED,
  relink: ENDS.STOPPED,
  deleteTakes: ENDS.FINISHED,
  tidyTakes: ENDS.FINISHED,
  findTidyTakes: ENDS.STOPPED,
  scan: ENDS.STOPPED,
  rescanRecent: ENDS.STOPPED,
  findMissing: ENDS.LEFT,
  driveCopies: ENDS.STOPPED,
  split: ENDS.STOPPED,
  repair: ENDS.STOPPED,
  convert: ENDS.STOPPED,
  rename: ENDS.FINISHED,
  audit: ENDS.STOPPED,
  deleteDemos: ENDS.FINISHED,
  findMultiMap: ENDS.STOPPED,
  findDamaged: ENDS.STOPPED,
  findRenames: ENDS.STOPPED,
  findByPlayer: ENDS.STOPPED,
  cacheAll: ENDS.STOPPED,
  mapDownload: ENDS.STOPPED,
  movieCopy: ENDS.STOPPED,
  hdSetup: ENDS.STOPPED,
  hdBuild: ENDS.STOPPED,
  hdPreview: ENDS.LEFT,
  blender: ENDS.STOPPED,
  overviewSave: ENDS.FINISHED,
  report: ENDS.FINISHED,
  updateDownload: ENDS.LEFT,
  hdMapList: ENDS.UNSAVED,
  hdStyle: ENDS.UNSAVED,
  reportText: ENDS.UNSAVED,
});

const pathOf = ({ path }) => ({ path });
const jobOf = ({ job }) => ({ job });
const nothing = () => undefined;

/** Work with a cancel command, called with `args` made from the running call's. */
const stoppedBy = (kind, stop, args = nothing) => ({ kind, stop: { command: stop, args } });
const asked = (kind) => ({ kind });

/**
 * The commands that are work, from the call until its answer. `kind` is
 * WORK_KINDS'; `stop` the command that cancels it, if there is one. Work that
 * goes on after its command answered (a review, the finish step) or that spans several
 * calls (a queue Split, Repair all) also tells running_work.js itself.
 */
export const ASKED_COMMANDS = Object.freeze({
  start_highlight_review: asked('gameLaunch'),
  launch_demo_preview: asked('gameLaunch'),
  send_preview_to_running_game: asked('gameLaunch'),
  watch_in_game: asked('gameLaunch'),
  obs_test_clip: asked('obsTest'),
  obs_test_analyze: stoppedBy('obsTest', 'obs_test_cancel'),
  obs_test_delete_take: asked('obsTest'),
  obs_recover_orphan: asked('obsRecover'),
  combine_clips: stoppedBy('combine', 'combine_cancel'),
  relink_rendered_clips: stoppedBy('relink', 'cancel_relink_rendered_clips'),
  delete_take_folders: asked('deleteTakes'),
  tidy_json_only_take_folders: asked('tidyTakes'),
  find_json_only_take_folders: stoppedBy('findTidyTakes', 'cancel_take_tidy_look'),
  scan_directory: stoppedBy('scan', 'cancel_scan', ({ scanId }) => ({ scanId })),
  start_local_copies: stoppedBy('driveCopies', 'cancel_local_copies'),
  split_demo_maps: stoppedBy('split', 'cancel_demo_split', pathOf),
  split_demo_auto: asked('split'),
  repair_demo_cmd: stoppedBy('repair', 'cancel_demo_repair', pathOf),
  convert_protocol47_demos_cmd: stoppedBy('convert', 'cancel_protocol47_run'),
  undo_protocol47_convert_cmd: stoppedBy('convert', 'cancel_protocol47_run'),
  demo_rename_apply: asked('rename'),
  demo_rename_undo: asked('rename'),
  run_demo_audit: stoppedBy('audit', 'cancel_audit'),
  delete_audit_files: asked('deleteDemos'),
  find_multi_map_demos_cmd: stoppedBy('findMultiMap', 'cancel_multi_map_scan'),
  find_damaged_demos_cmd: stoppedBy('findDamaged', 'cancel_damaged_scan'),
  find_protocol47_demos_cmd: stoppedBy('findDamaged', 'cancel_protocol47_scan'),
  demo_rename_list: stoppedBy('findRenames', 'demo_rename_cancel'),
  find_demos_by_player: stoppedBy('findByPlayer', 'cancel_player_search'),
  download_map: stoppedBy('mapDownload', 'cancel_map_download', jobOf),
  fetch_missing_wads: stoppedBy('mapDownload', 'cancel_wad_download', jobOf),
  start_movie_copy: stoppedBy('movieCopy', 'cancel_movie_copy'),
  hd_setup_tools: stoppedBy('hdSetup', 'hd_cancel', jobOf),
  hd_build: stoppedBy('hdBuild', 'hd_cancel', jobOf),
  hd_preview: asked('hdPreview'),
  blender_run: stoppedBy('blender', 'blender_cancel'),
  overview_export: asked('overviewSave'),
  overview_export_hd: asked('overviewSave'),
  save_problem_report: asked('report'),
  prepare_report: asked('report'),
  send_ready_report: asked('report'),
  send_waiting_report: asked('report'),
  download_update: asked('updateDownload'),
});

/** The commands ending Studio needn't ask about, by why. */
export const NOT_ASKED_COMMANDS = Object.freeze({
  'asked about elsewhere: the batch has its own question, and the queue, the render list and the analyzer cache say themselves whether they run': [
    'start_capture_batch', 'start_queued_render', 'cache_demos', 'obs_test_watch_start',
  ],
  'ends Studio itself, after the question': ['install_update', 'restart_app'],
  'stops or answers other work': [
    'cancel_audit', 'cancel_capture_batch', 'cancel_damaged_scan', 'cancel_demo_cache', 'cancel_demo_repair',
    'cancel_demo_split', 'cancel_local_copies', 'cancel_map_download', 'cancel_movie_copy', 'cancel_multi_map_scan',
    'cancel_player_search', 'cancel_protocol47_run', 'cancel_protocol47_scan', 'cancel_queued_render_jobs',
    'cancel_relink_rendered_clips', 'cancel_render_job', 'cancel_render_jobs', 'cancel_scan', 'cancel_take_checks',
    'cancel_take_previews', 'cancel_take_tidy_look', 'cancel_wad_download', 'combine_cancel', 'demo_rename_cancel',
    'hd_cancel', 'blender_cancel', 'obs_test_cancel', 'queue_match_groups_cancel', 'stop_batch_after_clip',
    'stop_highlight_review', 'game_review_progress', 'game_review_finished', 'wait_for_batch_start',
  ],
  'written in one step (a finished file takes the old one\'s place), or a line of a list or a setting': [
    'log_frontend_event', 'save_settings', 'save_project_session', 'convert_project_file', 'review_library_update',
    'overview_save_edits', 'overview_reset_edits', 'add_map_build', 'add_crosshair_file', 'set_player_overrides',
    'set_menu_scale', 'set_dem_open_with', 'hd_set_python', 'hd_set_upscaler', 'hd_save_style', 'hd_remove_style',
    'hd_save_map_list', 'blender_set_exe', 'link_hlae_ffmpeg', 'vegas_install_script', 'forget_protocol47_convert_cmd',
    'discard_ready_report', 'delete_waiting_report', 'dismiss_crash_notice', 'set_crash_prompt',
    'take_hints_follow_ah_notice', 'take_pov_own_spray_notice', 'take_unread_settings_notice',
    'take_settings_reset_notice', 'take_protocol47_recovery_cmd', 'take_open_files',
    'queue_render_batch', 'recover_render_batch', 'discard_render_autosave', 'remove_render_job', 'remove_render_jobs',
    'reset_render_job', 'reset_render_jobs', 'clear_render_queue', 'set_render_job_codec',
  ],
  'carries on by itself the next time Studio starts': ['catch_up_unwatched_batches', 'send_waiting_reports'],
  'starts, stops or shows another program, which goes on without Studio': [
    'launch_obs', 'launch_standalone_game', 'start_steam', 'close_running_game', 'kill_engine_processes',
    'play_video', 'reveal_in_explorer', 'open_recycle_bin',
  ],
  'read again when its page or demo is next opened, and started by Studio or over in seconds': [
    'analyze_demo_full', 'browse_directory', 'builtin_command_profiles', 'calculate_export_pool_space',
    'capture_folder_drives', 'capture_pool_room', 'changed_demos', 'check_demo_maps', 'check_engine_build',
    'check_engine_processes', 'check_for_update', 'check_hlae_ffmpeg', 'check_render_autosave', 'check_running_game',
    'combine_plan', 'count_demo_files_in_folder', 'crash_map_warnings', 'crash_notices', 'crosshair_sprite_image',
    'default_browse_dir', 'default_projects_dir', 'dem_open_with_status', 'demo_map_segments', 'demo_missing_wads',
    'demo_rename_undoable', 'demo_repairable', 'demo_split_status', 'demos_on_google_drive', 'demos_without_directory',
    'diagnose_capture_output_paths', 'diagnose_executable_paths', 'engine_packet_entity_limit', 'estimate_rescan',
    'file_dialog_shown', 'files_exist', 'find_installs', 'follow_relocated_demos', 'game_folder_language_file',
    'get_activity_log_path', 'get_export_pool_free_gb', 'get_render_jobs', 'get_render_required_estimate_gb',
    'get_settings', 'get_weapon_display_names', 'hd_misses', 'hd_status', 'hd_world_coverage',
    'hook_dll_override_allowed', 'index_demo_players', 'is_debug_build', 'list_crosshair_sprites', 'list_fixed_drives',
    'list_game_folders', 'list_hook_dlls', 'list_logo_pngs', 'load_map_overview', 'load_project_session',
    'local_copy_room', 'local_git_branch', 'locate_missing_demos', 'locate_rendered_videos', 'lookup_demo_players',
    'match_demo_files', 'measure_take_folders', 'menu_scale_status', 'movie_copy_plan', 'obs_check_orphan',
    'obs_test_connection', 'open_game_map_warnings', 'overview_flag_icons', 'overview_installs', 'overview_load_edits',
    'overview_maps', 'overview_scene', 'overview_screen_height', 'pick_path_states', 'pick_user_folders',
    'plan_map_builds', 'project_convert_offer', 'protocol47_undoable_cmd', 'queue_match_groups', 'read_cfg_commands',
    'read_demo_heads', 'release_history', 'render_ffmpeg_found', 'report_check_files', 'report_files',
    'report_versions', 'review_library_all', 'review_library_get', 'roll_floors', 'running_game_for_batch',
    'scan_demo_folders', 'scan_game_configs', 'setting_values', 'sort_dropped_paths', 'steam_state',
    'system_memory_bytes', 'take_capture_states', 'take_checks', 'take_preview_sheet', 'take_preview_thumb',
    'validate_paths', 'waiting_reports', 'blender_status',
  ],
});

/** Cancels whose work Studio does by itself in the background, so nothing asks
 *  about it. Every other command named like a cancel must stop asked work. */
export const BACKGROUND_CANCELS = Object.freeze([
  'cancel_take_checks', 'cancel_take_previews', 'queue_match_groups_cancel',
]);

/** Cancels the work's own feature calls, rather than an entry of ASKED_COMMANDS. */
export const FEATURE_CANCELS = Object.freeze([
  'cancel_capture_batch', 'cancel_demo_cache', 'stop_highlight_review',
  'cancel_render_job', 'cancel_render_jobs', 'cancel_queued_render_jobs',
]);
