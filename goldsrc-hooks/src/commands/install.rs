//! `install`: registers every `ds_*` cvar and command, in the order the
//! console's cvar list and type-ahead show them.

use std::sync::atomic::Ordering;

use super::poll::poll;
use super::status::cmd_status;
use super::*;
use crate::engine;
use crate::{
    anim_fix, decals, demo_list_folders, demo_other_drives, demo_seek, ex_interp, missing_shots,
    overview_map, spectator_target, texture_hires, window_layout,
};

/// Registers the console surface. Must be called after `engine::engfuncs()`
/// returns `Some`.
///
/// The defaults handed to the engine are whatever the environment variables
/// already put in the flags, so `GOLDSRC_HOOKS_SPEC_MATCH_POV=1` starts the session
/// with it on — and a value in a `.cfg` or on the launch line, applied after
/// registration, wins over it.
pub fn install() {
    if engine::engfuncs().is_none() {
        unsafe {
            crate::debug::report(
                "commands::install called before engfuncs were captured -- this is a bug in install ordering",
            )
        };
        return;
    }

    // `ds_debug_status` is a command: it takes no value, so there is nothing
    // for a cvar to hold.
    add_command(STATUS_NAME, cmd_status);

    // Always commands, never cvars: both have subcommands and a variable
    // number of arguments, which a cvar's single value cannot carry.
    add_commands(crate::deathmsg::COMMAND_NAMES, crate::deathmsg::command);
    add_commands(crate::msglog::COMMAND_NAMES, crate::msglog::command);
    add_commands(crate::objicons::COMMAND_NAMES, crate::objicons::command);
    add_commands(crate::hide_asset::COMMAND_NAMES, crate::hide_asset::command);
    add_commands(
        texture_hires::MISSES_COMMAND_NAMES,
        texture_hires::misses_command,
    );
    add_command(CLEAR_DECALS_NAME, decals::command);
    add_command(crate::demo_reload::NAME, crate::demo_reload::command);
    crate::demo_reload::install();
    crate::hlae_recording::install();
    crate::connect_guard::install();
    crate::restart_guard::install();
    crate::spec_mode_guard::install();
    crate::events::install();
    // The rest of what a review locks is wrapped by its poll as it appears.
    crate::review_lock::console::install();
    add_command(OVERVIEWMAP_NAME, overview_map::command);
    add_command(demo_seek::SEEK_TO_NAME, demo_seek::seek_to);
    add_command(demo_seek::SEEK_BY_NAME, demo_seek::seek_by);
    add_command(crate::studio_panel::NAME, crate::studio_panel::command);
    add_command(crate::review::NAME, crate::review::command);
    add_command(crate::schedule::NAME, crate::schedule::command);
    add_command(crate::batch::NAME, crate::batch::command);
    add_command(crate::spray::NAME, crate::spray::command);
    add_command(crate::player_names::NAME, crate::player_names::command);
    // Renamed `ds_` names: deprecated commands that pass their arguments on
    // to the new name (#1877), or only print it when its meaning changed.
    crate::old_name_notice::install();

    // Standalone, like `ds_hd_enabled`: the seek reads it when it runs,
    // so it needs no poll.
    if let Some(cvar) = register(demo_seek::SKIP_BETWEEN_NAME, "0") {
        demo_seek::SKIP_BETWEEN.set_cvar(cvar);
    }
    add_command(
        crate::spectator_follow::TARGET_NAME,
        crate::spectator_follow::target_command,
    );
    add_command(crate::position::NAME, crate::position::command);
    add_command(crate::debug_texture::NAME, crate::debug_texture::command);
    add_command(
        crate::map_light::RELOAD_NAME,
        crate::map_light::reload_command,
    );

    // Standalone, like `ds_hd_enabled`: the hooks read it when the
    // Load Demo window asks for its list, so it needs no poll.
    if let Some(cvar) = register(demo_list_folders::NAME, "1") {
        demo_list_folders::FOLDERS.set_cvar(cvar);
    }
    // Read by the file system's Open hook on a `D:/...` name (#776).
    if let Some(cvar) = register(demo_other_drives::NAME, "1") {
        demo_other_drives::SETTING.set_cvar(cvar);
    }
    // The three below default off (0.2.0): each lists more by reading every
    // folder, which slows the window on a big demo library.
    if let Some(cvar) = register(demo_list_folders::HIDE_EMPTY.name, "0") {
        demo_list_folders::HIDE_EMPTY.set_cvar(cvar);
    }
    if let Some(cvar) = register(demo_list_folders::COUNT_SUBFOLDERS.name, "0") {
        demo_list_folders::COUNT_SUBFOLDERS.set_cvar(cvar);
    }
    // Off by default (see forcehltv_now's module doc); read when
    // dem_forcehltv runs, so it needs no poll.
    if let Some(cvar) = register(crate::forcehltv_now::NAME, "0") {
        crate::forcehltv_now::SETTING.set_cvar(cvar);
    }
    // On by default (#798); read by fast_load::poll each frame.
    if let Some(cvar) = register(crate::fast_load::NAME, "1") {
        crate::fast_load::SETTING.set_cvar(cvar);
    }
    if let Some(cvar) = register(demo_list_folders::SHOW_COUNTS.name, "0") {
        demo_list_folders::SHOW_COUNTS.set_cvar(cvar);
    }

    // Standalone, like `ds_hd_enabled`: window_layout reads them where
    // it walks the windows, so they need no poll here.
    // Both on by default: they change only DoD Studio's own window, nothing
    // about what a demo looks or sounds like (#1740).
    if let Some(cvar) = register(window_layout::RESIZABLE_NAME, "1") {
        window_layout::RESIZABLE.set_cvar(cvar);
    }
    if let Some(cvar) = register(window_layout::REMEMBER_NAME, "1") {
        window_layout::REMEMBER.set_cvar(cvar);
    }

    // Both on by default: the window is how DoD
    // Studio's console and playback controls are reached.
    if let Some(cvar) = register(crate::studio_panel::VIEWDEMO_NAME, "1") {
        crate::studio_panel::VIEWDEMO_IN_PANEL.set_cvar(cvar);
    }
    if let Some(cvar) = register(crate::studio_panel::CONSOLE_NAME, "1") {
        crate::studio_panel::CONSOLE_IN_PANEL.set_cvar(cvar);
    }
    // On by default too: it only shows anything on the layout Studio's own
    // launch ships, so nothing changes for a game started another way.
    if let Some(cvar) = register(crate::demo_bar_progress::NAME, "1") {
        crate::demo_bar_progress::SETTING.set_cvar(cvar);
    }
    // The review's on-screen panel and answer keys (#660), both on: they
    // only show or take a key while a review runs.
    if let Some(cvar) = register(crate::review_keys::KEYS.name, "1") {
        crate::review_keys::KEYS.set_cvar(cvar);
    }
    if let Some(cvar) = register(crate::review_keys::INFO.name, "1") {
        crate::review_keys::INFO.set_cvar(cvar);
    }
    // On by default: a problem said only in the closed console goes unseen,
    // and none is ever drawn into a capture (#1602).
    if let Some(cvar) = register(crate::notice::SETTING.name, "1") {
        crate::notice::SETTING.set_cvar(cvar);
    }

    let bit = |flag: bool| if flag { "1" } else { "0" };
    let spec_match_pov = register(SPEC_MATCH_POV_NAME, &anim_fix::level().to_string());
    let held_models = register(
        HELD_MODELS_NAME,
        bit(anim_fix::LOG_HELD_MODELS.load(Ordering::Relaxed)),
    );
    let spectator_target_log = register(
        SPECTATOR_TARGET_LOG_NAME,
        bit(spectator_target::LOG.load(Ordering::Relaxed)),
    );
    // These four default to the game's own behaviour (0): hiding part of the
    // HUD is a big change not everyone wants, so it waits to be asked for.
    let scoreboard_cvar = register(SCOREBOARD_NAME, "0");
    let voice_cvar = register(VOICE_NAME, "0");
    let crosshair_cvar = register(CROSSHAIR_NAME, "0");
    let crosshair_scale_cvar = register(CROSSHAIR_SCALE_NAME, "1");
    let hand_signals_cvar = register(HAND_SIGNALS_NAME, "0");
    // Defaults to the engine's own ceiling, so registering it changes nothing
    // until someone asks for more.
    let ex_interp_cvar = register(EX_INTERP_NAME, &ex_interp::STOCK_MS.to_string());
    // Independent of whether the hook itself installed this session (gated
    // separately by GOLDSRC_HOOKS_TEXTURE_HIRES) -- registering the cvar
    // either way means the type-ahead and .cfg/launch-line all work the same
    // as every other setting here, even before the hook is proven enough to
    // default on.
    // A string, read once when the HD folders are first indexed (the first map
    // load), so it sits outside the polled set below; the HD textures fall
    // back to their default style without it.
    if let Some(style) = register(texture_hires::STYLE_NAME, texture_hires::DEFAULT_STYLE) {
        texture_hires::STYLE_CVAR.set(style);
    }
    // Same for the HD switch; texture_hires::poll_hd follows it, and installs
    // the hook if it's turned on in a session that started without it.
    if let Some(hd) = register(texture_hires::HD_NAME, bit(texture_hires::enabled())) {
        texture_hires::HD_CVAR.set(hd);
    }
    if let Some(gun_log) = register(crate::gun_log::NAME, "0") {
        crate::gun_log::CVAR.set(gun_log);
    }
    if let Some(shaders) = register(crate::world_shaders::NAME, "0") {
        crate::world_shaders::CVAR.set(shaders);
    }
    if let Some(map_text) = register(crate::map_text::NAME, "0") {
        crate::map_text::CVAR.set(map_text);
    }
    if let Some(clan_text) = register(crate::clan_text::NAME, "0") {
        crate::clan_text::CVAR.set(clan_text);
    }
    if let Some(center_text) = register(crate::center_text::NAME, "0") {
        crate::center_text::CVAR.set(center_text);
    }
    if let Some(spectator_text) = register(crate::spectator_text::NAME, "0") {
        crate::spectator_text::CVAR.set(spectator_text);
    }
    if let Some(plugin_text) = register(crate::plugin_text::NAME, "0") {
        crate::plugin_text::CVAR.set(plugin_text);
    }
    if let Some(teammate_info) = register(crate::teammate_info::NAME, "0") {
        crate::teammate_info::CVAR.set(teammate_info);
    }
    // The chat where the game puts it unless asked (#1740, part of #266).
    if let Some(chat) = register(crate::chat_position::NAME, crate::chat_position::DEFAULT) {
        crate::chat_position::CVAR.set(chat);
    }
    // Off by default (#1770); `1` hides the recorder's own MG reload prompt
    // (#342).
    if let Some(mg_hint) = register(crate::mg_reload_hint::NAME, crate::mg_reload_hint::DEFAULT) {
        crate::mg_reload_hint::CVAR.set(mg_hint);
    }
    // Off by default: a demo shows its recorded hint box as stock; `1` lets
    // the viewer's `_ah` decide (#1819).
    if let Some(follow_ah) = register(crate::hint_panel::NAME, crate::hint_panel::DEFAULT) {
        crate::hint_panel::CVAR.set(follow_ah);
    }
    if let Some(voice_menus) = register(crate::voice_menus::NAME, "0") {
        crate::voice_menus::CVAR.set(voice_menus);
    }
    // Same again: read by the HUD_DirectorMessage trampoline itself, not
    // polled.
    if let Some(hltv_messages) = register(crate::hltv_messages::NAME, "0") {
        crate::hltv_messages::CVAR.set(hltv_messages);
    }
    // The same: a switch of its own, off until asked for.
    if let Some(bars) = register(crate::spectator_bars::NAME, "0") {
        crate::spectator_bars::CVAR.set(bars);
    }
    if let Some(lock) = register(crate::spectator_follow::LOCK_NAME, "0") {
        crate::spectator_follow::CVAR.set(lock);
    }
    if let Some(deathcam) = register(crate::spectator_deathcam::NAME, "0") {
        crate::spectator_deathcam::CVAR.set(deathcam);
    }
    if let Some(icons) = register(crate::overview_players::NAME, "0") {
        crate::overview_players::CVAR.set(icons);
    }
    if let Some(marker) = register(crate::overview_marker::NAME, "0") {
        crate::overview_marker::CVAR.set(marker);
    }
    if let Some(speaker) = register(crate::overview_speaker::NAME, "0") {
        crate::overview_speaker::CVAR.set(speaker);
    }
    // On by default, a fault fix (#2042): `1` holds a model the game turns
    // round for a frame (#927), which nobody would choose to see. Like every
    // fault fix, registered at its saved value (`studio_panel::READ_AT_START`).
    let flicker = crate::studio_panel::start_value(crate::strafe_twitch::NAME);
    if let Some(flicker) = register(crate::strafe_twitch::NAME, &flicker) {
        crate::strafe_twitch::FIX_MODEL_FLICKER.set_cvar(flicker);
    }
    // On by default (#2042): `1` drops a reset recorded for another player's
    // weapon switch (#1768). Read only while match POV drives the view, so
    // match POV switches it; `0` keeps the recorded resets, for a diagnosis.
    let skip = crate::studio_panel::start_value(crate::anim_fix::RECORDED_RESETS_NAME);
    if let Some(skip) = register(crate::anim_fix::RECORDED_RESETS_NAME, &skip) {
        crate::anim_fix::SKIP_RECORDED_RESETS.set_cvar(skip);
    }
    // Off by default (#1822); `1` plays the rounds a demo left silent
    // (#1036). One switch for every gunshot path, read by
    // `missing_shots::poll` and `pov_recorder_shots::poll` themselves; `2`
    // also logs every round.
    if let Some(restore) = register(missing_shots::NAME, "0") {
        missing_shots::SETTING.set_cvar(restore);
    }
    // Off by default (#1770); `1` shows the sniper scope the player saw.
    if let Some(scope) = register(crate::demo_scope::NAME, crate::demo_scope::DEFAULT) {
        crate::demo_scope::CVAR.set(scope);
    }
    if let Some(background) = register(crate::run_in_background::NAME, "0") {
        crate::run_in_background::CVAR.set(background);
    }
    if let Some(times) = register(crate::frame_times::NAME, "0") {
        crate::frame_times::CVAR.set(times);
    }
    // On by default, like the crash recorder: it only reads, and a freeze
    // with nothing recorded can't be fixed. The watchdog runs either way; an
    // unregistered cvar reads as the default.
    if let Some(hang) = register(crate::hang::NAME, &crate::hang::DEFAULT_SECONDS.to_string()) {
        crate::hang::CVAR.set(hang);
    }
    crate::hang::start();
    add_command(
        crate::hang::test_command::NAME,
        crate::hang::test_command::command,
    );
    if let Some(cloak) = register(crate::hlae_window::CLOAK_NAME, "0") {
        crate::hlae_window::CLOAK_CVAR.set(cloak);
    }
    if let Some(bob) = register(crate::pov_live_bob::NAME, "0") {
        crate::pov_live_bob::CVAR.set(bob);
    }
    if let Some(log) = register(crate::pov_live_bob::LOG_NAME, "0") {
        crate::pov_live_bob::LOG_CVAR.set(log);
    }
    if let Some(blood) = register(crate::own_blood::NAME, "0") {
        crate::own_blood::CVAR.set(blood);
    }
    if let Some(gun_fov) = register(crate::gun_fov::NAME, "0") {
        crate::gun_fov::CVAR.set(gun_fov);
    }
    if let Some(info) = register(crate::nameplates::NAME, "0") {
        crate::nameplates::CVAR.set(info);
    }
    // Off by default: players shown through every wall change the whole picture
    // (#1297).
    if let Some(xray) = register(crate::spec_xray::NAME, "0") {
        crate::spec_xray::XRAY.set_cvar(xray);
    }
    {
        use crate::crosshair_outline as outline;
        use crate::crosshair_scale as scale;
        use crate::pov_crosshair_gap as pov_gap;
        use crate::spec_xray::colour;
        if let Some(pixel_perfect) =
            register(scale::PIXEL_PERFECT.name, scale::PIXEL_PERFECT_DEFAULT)
        {
            scale::PIXEL_PERFECT.set_cvar(pixel_perfect);
        }
        // Off by default: a moving crosshair changes a POV demo's look
        // (#1823).
        if let Some(dynamic) = register(pov_gap::NAME, pov_gap::DEFAULT) {
            pov_gap::DYNAMIC.set_cvar(dynamic);
        }
        if let Some(size) = register(outline::SIZE_NAME, "0") {
            outline::SIZE.set(size);
        }
        if let Some(colour) = register(outline::COLOR_NAME, outline::COLOR_DEFAULT) {
            outline::COLOR.set(colour);
        }
        if let Some(allies) = register(colour::ALLIES_NAME, colour::ALLIES_DEFAULT) {
            colour::ALLIES.set(allies);
        }
        if let Some(axis) = register(colour::AXIS_NAME, colour::AXIS_DEFAULT) {
            colour::AXIS.set(axis);
        }
    }
    if let Some(weather) = register(crate::map_weather::NAME, "0") {
        crate::map_weather::CVAR.set(weather);
    }
    if let Some(wind) = register(crate::map_wind::NAME, crate::map_wind::DEFAULT) {
        crate::map_wind::CVAR.set(wind);
    }
    // Standalone: read by demo_reload's playdemo/viewdemo wrappers.
    if let Some(cvar) = register(crate::map_cfgs::NAME, "1") {
        crate::map_cfgs::SETTING.set_cvar(cvar);
    }
    // On by default: a map without a light file is left alone (#1312).
    if let Some(cvar) = register(crate::map_light::NAME, "1") {
        crate::map_light::SETTING.set_cvar(cvar);
    }
    // On by default, a fault fix (#2042); `1` redraws a demo recorded on an
    // older build of its map (#1540).
    let old_build = crate::studio_panel::start_value(crate::map_old_build::NAME);
    if let Some(cvar) = register(crate::map_old_build::NAME, &old_build) {
        crate::map_old_build::SETTING.set_cvar(cvar);
    }
    // Every change to a demo's picture is opt-in, each with its own switch
    // (#1822), except the fault fixes, on by default and still switches: the
    // dark first demo (#1933, `READ_AT_START`), the stuck pitch (#1958), and
    // #2042's relight on a gamma change, map models under `dem_forcehltv`,
    // chase culling and dark sprites (`READ_AT_START`).
    // Each is read where its fix acts: the lightmap detour and
    // flush at a map load or gamma change, the sprite upload patch by
    // `sprite_blend::poll`, the rest every frame. The fault fixes start at
    // their saved value (`studio_panel::READ_AT_START`): the saved settings
    // are otherwise applied at the first frame, after a demo named at launch
    // has loaded its map and after that frame has read each of them.
    let lightmap_gamma = crate::studio_panel::start_value(crate::lightmap_gamma::NAME);
    if let Some(cvar) = register(crate::lightmap_gamma::NAME, &lightmap_gamma) {
        crate::lightmap_gamma::SETTING.set_cvar(cvar);
    }
    let relight = crate::studio_panel::start_value(crate::lightmap_rebuild::NAME);
    if let Some(cvar) = register(crate::lightmap_rebuild::NAME, &relight) {
        crate::lightmap_rebuild::SETTING.set_cvar(cvar);
    }
    let env_models = crate::studio_panel::start_value(crate::env_models::NAME);
    if let Some(cvar) = register(crate::env_models::NAME, &env_models) {
        crate::env_models::SETTING.set_cvar(cvar);
    }
    if let Some(cvar) = register(crate::spectator_hud::NAME, "0") {
        crate::spectator_hud::SETTING.set_cvar(cvar);
    }
    if let Some(cvar) = register(crate::spectator_stuck_pitch::NAME, "1") {
        crate::spectator_stuck_pitch::SETTING.set_cvar(cvar);
    }
    let chase = crate::studio_panel::start_value(crate::spectator_chase_pvs::NAME);
    if let Some(cvar) = register(crate::spectator_chase_pvs::NAME, &chase) {
        crate::spectator_chase_pvs::SETTING.set_cvar(cvar);
    }
    if let Some(cvar) = register(crate::pov_map_keys::NAME, "0") {
        crate::pov_map_keys::SETTING.set_cvar(cvar);
    }
    let sprite_blend = crate::studio_panel::start_value(crate::sprite_blend::NAME);
    if let Some(cvar) = register(crate::sprite_blend::NAME, &sprite_blend) {
        crate::sprite_blend::SETTING.set_cvar(cvar);
    }
    if let Some(cvar) = register(crate::weapon_list::NAME, "0") {
        crate::weapon_list::SETTING.set_cvar(cvar);
    }
    for family in crate::map_sounds::Family::ALL {
        if let Some(mute) = register(family.setting(), "0") {
            family.cvar().set(mute);
        }
    }
    if let Some(far) = register(crate::headshot_sound::NAME, "0") {
        crate::headshot_sound::CVAR.set(far);
    }
    if let Some(pov) = register(crate::headshot_sound::POV_FARTHER_NAME, "0") {
        crate::headshot_sound::POV_FARTHER.set(pov);
    }
    if let Some(louder) = register(crate::headshot_sound::LOUDER_NAME, "0") {
        crate::headshot_sound::LOUDER.set(louder);
    }
    if let Some(pov) = register(crate::headshot_sound::POV_LOUDER_NAME, "0") {
        crate::headshot_sound::POV_LOUDER.set(pov);
    }
    if let Some(log) = register(crate::map_sounds::LOG_NAME, "0") {
        crate::map_sounds::LOG_CVAR.set(log);
    }
    // Off unless Studio turns it on: a game not started from Studio keeps
    // its own sprays and crosshair (#428).
    if let Some(overrides) = register(crate::player_overrides::NAME, "0") {
        crate::player_overrides::CVAR.set(overrides);
    }
    if let (Some(flash), Some(shake)) = (
        register(crate::screen_effects::FLASH_NAME, "0"),
        register(crate::screen_effects::SHAKE_NAME, "0"),
    ) {
        crate::screen_effects::FLASH.set(flash);
        crate::screen_effects::SHAKE.set(shake);
    }
    if let Some(behind) = register(crate::hlae_window::NAME, "0") {
        crate::hlae_window::CVAR.set(behind);
    }
    if let Some(keep) = register(crate::detail_cache::KEEP_NAME, "0") {
        crate::detail_cache::KEEP.set(keep);
    }
    let texture_hires_log_cvar = register(
        TEXTURE_HIRES_LOG_NAME,
        bit(texture_hires::LOG_TEXTURE_LOADS.load(Ordering::Relaxed)),
    );

    // The cvars `poll` reads. One that didn't register stays null, `poll`
    // skips it, and `register` has already logged which and why.
    let mut all_registered = true;
    for (cvar, registered) in [
        (&CVAR_SPEC_MATCH_POV, spec_match_pov),
        (&CVAR_HELD_MODELS, held_models),
        (&CVAR_SPECTATOR_TARGET_LOG, spectator_target_log),
        (&CVAR_SCOREBOARD, scoreboard_cvar),
        (&CVAR_VOICE, voice_cvar),
        (&CVAR_CROSSHAIR, crosshair_cvar),
        (&CVAR_HAND_SIGNALS, hand_signals_cvar),
        (&CVAR_EX_INTERP, ex_interp_cvar),
        (&CVAR_CROSSHAIR_SCALE, crosshair_scale_cvar),
        (&CVAR_TEXTURE_HIRES_LOG, texture_hires_log_cvar),
    ] {
        match registered {
            Some(registered) => cvar.set(registered),
            None => all_registered = false,
        }
    }
    // Either way: half of `poll` needs no cvar at all (#324).
    engine::set_per_frame_prologue(poll);

    if all_registered {
        unsafe {
            crate::debug::report(&format!(
                "commands: registered cvars {SPEC_MATCH_POV_NAME}, {HELD_MODELS_NAME}, {SPECTATOR_TARGET_LOG_NAME}, {SCOREBOARD_NAME}, {VOICE_NAME}, {CROSSHAIR_NAME}, {HAND_SIGNALS_NAME}, {EX_INTERP_NAME}, {TEXTURE_HIRES_LOG_NAME} and command {STATUS_NAME}"
            ))
        };
    }
}
