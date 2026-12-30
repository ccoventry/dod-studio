//! Every console name the hook registered before #555, with the name that
//! replaced it (the signed-off table on #555), and the few `ds_` names
//! renamed since (at the end). #555 changed the prefix
//! (`dodstudio_` to `ds_`) and put the area a name belongs to second
//! (`ds_hud_hide_scoreboard`), so a new name is not the old one with the
//! prefix swapped: it comes from this table.
//!
//! DoD Studio's own files read as the new names: the in-game window's layouts
//! and the settings its Settings tab once saved (`names::current_name`). So do
//! Studio's settings, which move to them, with a warning for the game's own
//! configs (`native::game_config::console_prefix`, which includes this file).
//! `studio/src/console_renames.js` is the copy Studio's frontend uses; a test
//! there checks it against this one.
//!
//! In the game, the `dodstudio_` names do nothing. The `ds_` rows are
//! deprecated names that still work (`old_name_notice.rs`, #1877): each is a
//! console command that runs its new name with the same arguments and says
//! the old one is deprecated, except the rows in [`MEANING_CHANGED`], which
//! only print the new name and set nothing (#1857).
//!
//! No `use` and no items but these two lists: `native` compiles this file as
//! a module of its own.

/// (old name, new name): the #555 names sorted by old name, then the `ds_`
/// names renamed since, oldest first. The #555 part is frozen: a name added
/// since #555 never had a `dodstudio_` one. A name since retired leaves the
/// table with it: `dodstudio_hide_hudelement` went with
/// `ds_hud_hide_element` (#342). `ds_hud_hide_hints` hid the hint box and
/// the MG reload prompt; since #1819 the hint box has
/// `ds_hud_hints_follow_ah`, so the name went to the prompt's setting.
/// A name renamed again points every older name straight at its newest
/// one (`dodstudio_pov_live_bob` and `ds_view_use_cl_bob` both give
/// `ds_view_follow_cl_bob`, #1847), since a lookup is one step.
pub const OLD_NAMES: &[(&str, &str)] = &[
    ("dodstudio_allow_shaders", "ds_map_allow_shaders"),
    ("dodstudio_batch", "ds_capture_batch"),
    ("dodstudio_clear_decals", "ds_map_clear_decals"),
    ("dodstudio_console_in_panel", "ds_ui_console_in_panel"),
    ("dodstudio_deathmsg", "ds_hud_deathmsg"),
    ("dodstudio_debug_cloak_instead", "ds_debug_cloak_instead"),
    ("dodstudio_debug_hd_misses", "ds_debug_hd_misses"),
    (
        "dodstudio_debug_keep_detail_cache",
        "ds_debug_keep_detail_cache",
    ),
    (
        "dodstudio_debug_log_spectator_target",
        "ds_debug_log_spectator_target",
    ),
    (
        "dodstudio_debug_log_texture_loads",
        "ds_debug_log_texture_loads",
    ),
    (
        "dodstudio_debug_log_weapon_model",
        "ds_debug_log_weapon_model",
    ),
    ("dodstudio_debug_msglog", "ds_debug_msglog"),
    ("dodstudio_debug_position", "ds_debug_position"),
    ("dodstudio_debug_status", "ds_debug_status"),
    ("dodstudio_demo_fast_load", "ds_demo_fast_load"),
    (
        "dodstudio_demo_list_count_subfolders",
        "ds_ui_demo_list_count_subfolders",
    ),
    ("dodstudio_demo_list_folders", "ds_ui_demo_list_folders"),
    (
        "dodstudio_demo_list_hide_empty",
        "ds_ui_demo_list_hide_empty",
    ),
    (
        "dodstudio_demo_list_show_counts",
        "ds_ui_demo_list_show_counts",
    ),
    ("dodstudio_demo_other_drives", "ds_demo_other_drives"),
    ("dodstudio_ex_interp_max", "ds_demo_ex_interp_max"),
    ("dodstudio_hd_enabled", "ds_hd_enabled"),
    ("dodstudio_hd_style", "ds_hd_style"),
    ("dodstudio_hide_asset", "ds_map_hide_asset"),
    ("dodstudio_hide_clan_text", "ds_hud_hide_clan_text"),
    ("dodstudio_hide_crosshair", "ds_hud_hide_crosshair"),
    ("dodstudio_hide_hand_signals", "ds_player_hide_hand_signals"),
    (
        "dodstudio_hide_headshot_red_screen",
        "ds_view_hide_headshot_red_screen",
    ),
    ("dodstudio_hide_hltv_messages", "ds_spec_hide_hltv_messages"),
    ("dodstudio_hide_map_text", "ds_hud_hide_map_text"),
    ("dodstudio_hide_scoreboard", "ds_hud_hide_scoreboard"),
    ("dodstudio_hide_screen_shake", "ds_view_hide_screen_shake"),
    ("dodstudio_hide_spectator_bars", "ds_spec_hide_bars"),
    ("dodstudio_hide_voice_menus", "ds_hud_hide_command_menus"),
    ("dodstudio_hud_map_players", "ds_hud_overview_players"),
    (
        "dodstudio_hud_map_team_marker",
        "ds_hud_overview_team_marker",
    ),
    (
        "dodstudio_mute_voice_commands",
        "ds_sound_mute_voice_commands",
    ),
    ("dodstudio_objectives", "ds_hud_objectives"),
    ("dodstudio_overviewmap", "ds_hud_overview_layout"),
    ("dodstudio_panel", "ds_ui_panel"),
    ("dodstudio_player_overrides", "ds_player_overrides"),
    ("dodstudio_pov_live_bob", "ds_view_follow_cl_bob"),
    ("dodstudio_reload_demo", "ds_demo_reload"),
    ("dodstudio_remember_window_layout", "ds_ui_remember_layout"),
    ("dodstudio_resizable_windows", "ds_ui_resizable_windows"),
    ("dodstudio_review", "ds_demo_review"),
    (
        "dodstudio_run_in_background",
        "ds_capture_run_in_background",
    ),
    ("dodstudio_schedule", "ds_capture_schedule"),
    ("dodstudio_seek_by", "ds_demo_seek_by"),
    ("dodstudio_seek_skip_between", "ds_demo_seek_skip_between"),
    ("dodstudio_seek_to", "ds_demo_seek_to"),
    ("dodstudio_show_demo_scope", "ds_hud_show_scope"),
    ("dodstudio_spec_deathcam", "ds_spec_deathcam"),
    ("dodstudio_spec_lock", "ds_spec_lock"),
    ("dodstudio_spec_match_pov", "ds_spec_match_pov"),
    ("dodstudio_spec_target", "ds_spec_target"),
    ("dodstudio_spray", "ds_player_spray"),
    (
        "dodstudio_stay_behind_while_capturing",
        "ds_capture_stay_behind",
    ),
    ("dodstudio_viewdemo_in_panel", "ds_ui_viewdemo_in_panel"),
    ("ds_hud_hide_hints", "ds_hud_hide_mg_hint"),
    ("ds_view_use_cl_bob", "ds_view_follow_cl_bob"),
    ("ds_hud_hide_voice_menus", "ds_hud_hide_command_menus"),
];

/// The `ds_` old names whose meaning changed with the rename, so a line with
/// one is not passed on to the new name: it only prints the new name and sets
/// nothing. `ds_hud_hide_hints` hid the hint box and the MG reload prompt;
/// its new name hides only the prompt (#1819), so passing a `1` on would
/// quietly bring the hint box back. Every other `ds_` row is passed on
/// (#1877), and so is a new row unless it is added here. Studio's warning
/// for the game's configs (`RENAMED_ADVICE` in
/// `studio/src/strings/capture_config.js`) names each one; a test there
/// checks it.
pub const MEANING_CHANGED: &[&str] = &["ds_hud_hide_hints"];
