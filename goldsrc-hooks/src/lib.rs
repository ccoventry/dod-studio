//! Standalone companion DLL for DoD 1.3 GoldSrc capture sessions, injected
//! into `hl.exe` alongside (not instead of) HLAE's own `AfxHookGoldSrc.dll`.
//!
//! Unlike patching HLAE's own source, this doesn't need HLAE's build
//! toolchain, and doesn't touch any function HLAE itself already hooks (see
//! `engine.rs` and `engine/` for exactly which functions this DLL depends on). It's built
//! as a separate workspace crate specifically so it doesn't have to live
//! inside a forked copy of HLAE's own repository. How it gets a foothold in
//! `client.dll` is genuinely non-obvious -- patching that DLL's export table
//! does nothing on a "secured" build, because the engine resolves the whole
//! client interface through a single `F` export instead. See `engine.rs`'s
//! module docs and `docs/goldsrc_client_dll_internals.md`.
//!
//! Implements two fixes and eight control surfaces, each independent of the
//! others and each safe to install without them:
//! - `ds_spec_match_pov`, one cvar over four modules, for making a
//!   spectated first-person view look like the player's own recording:
//!   - `anim_fix`: drive the first-person viewmodel's animations -- shoot,
//!     reload, draw, idle, grenades -- which the engine otherwise leaves
//!     static. Full design write-up in `docs/goldsrc_hltv_animation_fix.md`.
//!   - `spectator_crosshair`: draw the spectator crosshair from the same
//!     sprite and tile a player's own `cl_xhair_style` picks, since the two
//!     are drawn by different code paths and do not otherwise share a look;
//!     for style 0, POV's red crosshair, with `spectator_crosshair_gap`
//!     giving it the spectated player's gap through `crosshair_gap`.
//!   - `spectator_eye`: the in-eye camera drops to the ground for a prone
//!     player, where the game leaves it at crouch height.
//!   - `spectator_gun`: the gun drops off the bottom of the screen when the
//!     player's own would (sprint, jump, prone, ladder).
//! - `missing_shots` and `pov_recorder_shots`: `ds_sound_restore_gunshots`,
//!   the gunshots a demo lost (#1036). An HLTV demo carries the fire event
//!   for well under half the rounds fired, a POV demo for about six in seven
//!   of the other players'; the rest are found from the shooter's body
//!   animation restarting and get the weapon's own event handler called for
//!   them (sound, flash, impact). A POV recorder's own unpredicted shots are
//!   found from his clip count instead (#1029).
//! - `strafe_twitch`: `ds_player_fix_model_flicker`, player models hold
//!   still for the frame an HLTV demo's clock steps back, which would turn a
//!   strafing model round (#927). Its own switch, not part of match POV: a
//!   bug in how the game draws, not a difference in what HLTV records.
//! - `spectator_deathcam`: `ds_spec_deathcam`, the game's own death cam
//!   when the watched player dies, as his recording shows it, instead of the
//!   rolled view from his dead eyes. Its own switch: a movie wants it, a
//!   shoutcast does not.
//! - `spectator_grenade`: `ds_spec_grenade_cam`, the view rides a thrown
//!   grenade from its first throw to its blast, through every hand that
//!   picks it up.
//! - `fire_sounds`: the `EV_PlaySound` hook `anim_fix` and the gunshot
//!   modules hear gunshots through, and `spectator_grenade` a blast. It
//!   changes no sound but the headshot's.
//! - `headshot_sound`: `ds_sound_headshot_farther`, the headshot sound
//!   (`player/helmet_hit.wav`) carries twice as far, through that hook.
//! - `deathmsg`: the `ds_hud_deathmsg` command -- raise the four-line cap on
//!   the kill feed, move it, hide frags, or inject one. HLAE's own
//!   `mirv_deathmsg` covers only `cstrike` and `tfc`, so none of it works for
//!   DoD. Full design write-up in `docs/goldsrc_death_notices.md`.
//! - `msglog`: the `ds_debug_msglog` command -- dump chosen DoD user messages
//!   and their payloads to the log, forwarded to the game untouched. Full
//!   design write-up in the module doc itself.
//! - `hide_asset`: the `ds_map_hide_asset list|add|del|clear` command
//!   (renamed from `ds_hide_sprite`, #333) -- suppress specific world entities
//!   by model path, an allow-list rather than a blanket toggle. Full design
//!   write-up in the module doc itself (issue #315).
//! - `map_old_build`: `ds_map_fix_old_build` -- a demo
//!   recorded on an older build of its map draws each brush entity with the
//!   piece its spawn bounds fit, or hides it when today's map has none, from
//!   `HUD_AddEntity` (#1540). Demo playback only; a demo on the map's own
//!   build is left as it is.
//! - `player_names`: the `ds_player_change_name add|list|remove|clear`
//!   command -- rename a player everywhere their name shows during playback,
//!   by SteamID, slot or `self`, for one demo or all, through a detour of
//!   client.dll's `pfnGetPlayerInfo` (#1021).
//! - `spectator_follow`: `ds_spec_lock`, which keeps the camera on a
//!   player through his death in an HLTV demo, and `ds_spec_target`,
//!   which puts it on a player by number (issue #206).
//! - `overview_players`: `ds_hud_overview_players`, which players get an
//!   icon on the overview map -- the game's own team, everyone, the other
//!   team, only the player being watched, or nobody (issue #304).
//! - `overview_marker`: `ds_hud_overview_team_marker`, which marks the
//!   player being watched in HLTV with his team's camera icon (#304), or
//!   leaves the camera icon off the map (`2`, #677).
//! - `overview_speaker`: `ds_hud_overview_hide_speaker`, which leaves the
//!   speaker icon off the players' overview map icons (#677).
//! - `demo_scope`: `ds_hud_show_scope`, which draws the sniper scope
//!   while a demo plays, in-eye with the watched player's rifle (#307).
//! - `run_in_background`: `ds_capture_run_in_background`, full speed while
//!   another window has the foreground (capture without the screen).
//! - `hlae_window`: `ds_capture_stay_behind`, the game window stays behind
//!   the user's windows while a batch records (1), or comes to the front with
//!   its title bar on (2).
//! - `capture_window_size`: with that at 2, a game window the user resized
//!   gets back the size it captures.
//! - `other_desktop`: a game started on a Windows desktop of its own never
//!   takes the pointer from the desktop in use; no setting.
//! - `scoreboard`: the `ds_hud_hide_scoreboard` cvar -- stop a POV demo's
//!   recorded TAB presses from putting the scoreboard over the shot, without
//!   editing `ScoreBoard.res`. Full design write-up in
//!   `docs/goldsrc_scoreboard.md`.
//! - `voice`: the `ds_sound_mute_voice_commands` cvar -- silence "fire in the
//!   hole!" and the rest, without overwriting the game's own `.wav` files.
//! - `voice_menus`: the `ds_hud_hide_command_menus` cvar -- hide the
//!   numbered voice-command menus and the hand-signal command menu a POV
//!   demo's player opened; and the menu half of `ds_hud_hide_plugin_text`,
//!   every other `ShowMenu` menu (#342).
//! - `hint_panel`: the `ds_hud_hints_follow_ah` cvar (off by default) -- with
//!   `ds_hud_hints_follow_ah 1`, in demo playback the viewer's own `_ah` decides whether DoD's auto-help
//!   hint panel opens, which the game leaves to the recording (#286, #1819).
//!   Live play is untouched.
//! - `chat_position`: the `ds_hud_chat_move_up` cvar (0 by default) -- draw
//!   the in-game chat that many pixels higher or lower (part of #266).
//! - `mg_reload_hint`: the `ds_hud_hide_mg_hint` cvar (off by default) --
//!   hide the machine gun's "Deploy your machine gun to Reload!" prompt
//!   (#342).
//! - `teammate_info`: the `ds_hud_hide_teammate_info` cvar -- hide the
//!   teammate name and health line under a POV demo's crosshair, through
//!   `hudelement`'s vftable stub (#342).
//! - `nameplates`: the `ds_spec_show_player_info` cvar -- a name, a
//!   health bar or both over each player drawn, in demo playback, from `player_info`'s read of
//!   `client.dll`'s `g_PlayerExtraInfo` (#1130).
//! - `weapon_list`: the `ds_hud_hide_weapon_list` cvar -- with it and the
//!   stock `hud_fastswitch 1`, keep the weapon-selection list off screen
//!   while a demo plays (#1032).
//! - `crosshair`: the `ds_hud_hide_crosshair` cvar -- hide the crosshair and have
//!   it stay hidden, which the stock `crosshair` cvar cannot do because
//!   `CHud::Redraw` forces the value back every frame.
//! - `crosshair_outline`: `ds_hud_crosshair_outline_size` and `_color` -- a drawn
//!   border around any crosshair, in the frame's own pixels (§5 of
//!   `docs/goldsrc_crosshair.md`).
//! - `crosshair_scale`: the `ds_hud_crosshair_scale` cvar -- draw the crosshair
//!   S times bigger, for movies at high resolutions (#1335), and
//!   `ds_hud_crosshair_pixel_perfect` -- draw it at exactly its own pixels, or the
//!   engine's own way, which `gl_spriteblend 0` makes bolder (#1740).
//! - `objicons`: the `ds_hud_objectives` command -- place the objective
//!   (territory flag) icon row and timer, which the game itself draws at a
//!   different y while spectating than it does in a POV demo, and scale
//!   both up for high resolutions. Full design write-up in
//!   `docs/goldsrc_objective_icons.md`.
//!
//! - `lightmap_gamma`: the first demo of a session no longer renders with its
//!   lighting far too dark (issue #365): the gamma tables are refreshed from the
//!   current cvars before a map's lightmaps are built, with
//!   `ds_map_fix_dark_first_load` (on by default, #1933); `GOLDSRC_HOOKS_LIGHTMAP_GAMMA=0` installs
//!   nothing. Pre-Anniversary only: the
//!   Anniversary engine rebuilds its lightmaps on a gamma change itself (#370).
//! - `lightmap_rebuild`: a `brightness`, `gamma` or `lightgamma` change
//!   relights the map on the pre-Anniversary engine too, as the Anniversary
//!   engine does (#662), with `ds_map_relight_on_gamma` (on by default, a
//!   fault fix, #2042);
//!   `GOLDSRC_HOOKS_LIGHTMAP_REBUILD=0` installs nothing.
//! - `hud_sprites`: `ds_map_hide_asset` for the HUD's own 2D sprites, by
//!   sheet path or `hud.txt` icon name, through client.dll's `SPR_*` engine
//!   function pointers (#808). Installed when client.dll initialises.
//! - `particle_hide`: `ds_map_hide_asset` for DoD's own particles (impact
//!   debris, the grenade dirt cloud, smoke trails), which never reach
//!   `HUD_AddEntity` (issue #614). Installed on the first `add`.
//! - `tempent_fix`: stop DoD's client crashing when the engine has no temp
//!   effect entity to give it (issue #374). On by default, since it only acts
//!   where the game would otherwise crash; `GOLDSRC_HOOKS_TEMPENT_FIX=0` turns
//!   it off.
//! - `hull_trace_guard`: stop the engine crashing when a player-movement trace
//!   walks a previous map's collision data (issue #384), and freezing when one
//!   starts or ends nowhere (issue #2407). On by default for the same reason;
//!   `GOLDSRC_HOOKS_HULL_TRACE_GUARD=0` turns it off.
//! - `demo_damage`: when a demo stops because its file is damaged (or
//!   `viewdemo` loads it only up to the damage), says so in the console, the
//!   DoD Studio window and on screen, and tells Studio over the events pipe
//!   and its game pipe (#1373).
//!   `GOLDSRC_HOOKS_DEMO_DAMAGE=0` turns it off.
//! - `demoplayer_dict_cache`: stop `DemoPlayer.dll` reading a freed array
//!   through its event dictionary's lookup cache, the 25th Anniversary crash
//!   on a second `viewdemo` of an HLTV demo (#1392). On by default for the
//!   same reason; `GOLDSRC_HOOKS_DEMOPLAYER_CACHE_FIX=0` turns it off.
//! - `demo_directory_reset`: a demo cut off before its end loads after another
//!   demo, not only as the session's first: `Core.dll`'s directory count read
//!   starts from 0, not the last demo's count (#1983). And one with two
//!   section marks in a row plays past them, up to the cut (#2273). Every
//!   engine build, 7561 included. On by default;
//!   `GOLDSRC_HOOKS_DEMO_DIRECTORY_RESET=0` turns it off.
//! - `demo_old_updates`: `viewdemo` plays through a long stall in a recorder's
//!   connection, where the server named a packet it no longer had and
//!   `Core.dll` built on it: the game stopped with "Server disconnected"
//!   (#2297). A packet that still comes up short of entities is stored with
//!   the ones it has. On by default; `GOLDSRC_HOOKS_DEMO_OLD_UPDATES=0` turns
//!   it off.
//! - `spectator_chase_pvs`: an HLTV demo's chase cameras draw the players and
//!   models around them, which the engine culled from the map's origin
//!   (issue #918), with `ds_spec_fix_chase_culling` (on by default, a fault
//!   fix, #2042);
//!   `GOLDSRC_HOOKS_CHASE_PVS=0` turns it off for the session.
//! - `spectator_stuck_pitch`: an HLTV demo's first-person view no longer stays
//!   level after a POV demo that ended with its recorder dead (issue #1958),
//!   with `ds_spec_fix_stuck_pitch` (on by default, a fault fix).
//! - `demo_list_folders`: the `ds_ui_demo_list_folders` cvar -- the Load
//!   Demo window lists folders (and `../`) as well as demos, and opens them,
//!   so `viewdemo` can reach demos outside `dod/` (issue #408).
//! - `demo_other_drives`: the `ds_demo_other_drives` cvar -- `viewdemo`
//!   and `playdemo` open a demo on another drive by its full path, through a
//!   swap of the file system's `Open` slot (issue #776).
//! - `engine_buttons`: a button inside a GameUI window whose command is
//!   `engine <console command>` runs it, as the ESC menu's entries do
//!   (issue #408). On by default, since it only acts on commands the window
//!   would drop; `GOLDSRC_HOOKS_ENGINE_BUTTONS=0` turns it off.
//! - `demo_seek`: the `ds_demo_seek_to` / `ds_demo_seek_by` commands --
//!   jump `viewdemo` playback to a time, as the demo editor's Goto does,
//!   through `DemoPlayer.dll`'s own interface (issue #405). Nothing calls them
//!   yet; they are there for a live test.
//! - `forcehltv_now`: the `ds_demo_forcehltv_now` cvar -- `dem_forcehltv`
//!   typed while a `viewdemo` demo plays loads it again that way and goes
//!   back to the same time, in-eye on the recorder going to HLTV, instead of
//!   waiting for the next `viewdemo`. Off by default.
//! - `forcehltv_camera`: a POV demo played as HLTV keeps its spectator
//!   camera: the player who holds the viewer's slot no longer resets it
//!   with every packet. On by default;
//!   `GOLDSRC_HOOKS_FORCEHLTV_CAMERA=0` turns it off.
//! - `frame_esc`: keep GameUI's windows -- the VCR bar, the events list, the
//!   Load Demo window, the console -- open when ESC is pressed on the 25th
//!   Anniversary build (issues #369, #408). Does nothing on the pre-Anniversary
//!   build, which never closed them; `GOLDSRC_HOOKS_FRAME_ESC=0` turns it off.
//! - `window_layout`: the `ds_ui_resizable_windows` and
//!   `ds_ui_remember_layout` cvars -- every GameUI window can be
//!   resized, and each comes back where it was left after a restart (#408).
//! - `studio_panel`: `ds_ui_panel` -- DoD Studio's own window in the game,
//!   a GameUI `Frame` with real tabs (a `PropertySheet` of `PropertyPage`s)
//!   and VCR buttons, each tab laid out by its own `.res` (#408, plan item 4).
//! - `events`: the game tells DoD Studio what a capture batch is doing over a
//!   second local named pipe, `\\.\pipe\dodstudio-hl-<pid>-events` (issue #434,
//!   step 1), instead of Studio reading `qconsole.log`. `GOLDSRC_HOOKS_EVENTS=0`
//!   turns it off.
//! - `batch_end`: when a batch's `BATCH_COMPLETE` goes by and no Studio is on
//!   the events pipe, the game quits itself after a few seconds instead of
//!   sitting there (issue #545). On with the events pipe.
//! - `pmove_guard`: stop the session's first demo crashing when it sends
//!   `InitHUD` before the engine has pointed `pmove` anywhere (issue #546).
//!   One pointer write at start-up, both builds. On by default;
//!   `GOLDSRC_HOOKS_PMOVE_GUARD=0` turns it off.
//! - `env_models`: a POV demo played as HLTV (`dem_forcehltv 1`) draws the
//!   map's own models (sandbags, banisters) again: the game's
//!   `CClientEnvModel::Think`, which that session never calls, is called once
//!   the models are loaded, with `ds_map_fix_forcehltv_models` (on by
//!   default, a fault fix, #2042). It also ends the copies of them that a
//!   demo starting over leaves, which slowed the game down (#2481), whatever
//!   the cvar says; `GOLDSRC_HOOKS_ENV_MODELS=0` turns both off for the
//!   session.
//! - `sprite_blend`: `gl_spriteblend 0` at the session's first sprite load no
//!   longer darkens sprites until the game restarts (issue #467). Two bytes in
//!   `GL_Upload32`, both builds, with `ds_view_fix_dark_sprites` (on by
//!   default, a fault fix, #2042);
//!   `GOLDSRC_HOOKS_SPRITEBLEND_FIX=0` leaves them alone.
//! - `game_dir_check`: demos recorded in `dod` play in a copy of the game
//!   folder (`-game dod_movies`), which the engine otherwise refuses with
//!   "Server is running game dod" (#402). One byte in `CL_ParseServerInfo`'s
//!   check, both builds; only when the game folder is not `dod`.
//! - `pov_crosshair_gap`: a POV demo's red crosshair (`cl_xhair_style 0`)
//!   opens while its recorder runs, as it did live, where the game, which
//!   reads the velocity only prediction writes, would keep it at rest. The
//!   red crosshair's gap call (`crosshair_gap`) gets the recorded velocity
//!   for the game's own gap function, only while a POV demo plays with
//!   `ds_hud_crosshair_follow_dynamic 1` (off by default, #1823); the stock
//!   `cl_dynamic_xhair` still decides within it.
//! - `demo_console_keys`: in a POV demo only the console key opens the
//!   console; the engine otherwise opens it for Alt (so Alt+Tab), Tab and
//!   every printable key, as it never does in an HLTV demo (#894). One byte in
//!   `Key_Event`, both builds. On by default;
//!   `GOLDSRC_HOOKS_DEMO_CONSOLE_KEYS=0` turns it off.
//! - `pov_map_keys`: `+map` and `+mapzoom` do nothing while a POV demo
//!   plays, so the recorder's presses can't leave `_cl_minimap` on the full
//!   map, which hides the crosshair and the flag row and never draws there
//!   (#1441), with `ds_hud_ignore_pov_map_keys 1`;
//!   `GOLDSRC_HOOKS_POV_MAP_KEYS=0` leaves the commands unwrapped.
//! - `remote`: DoD Studio can send console commands to the running game over
//!   a local named pipe, `\\.\pipe\dodstudio-hl-<pid>` (issue #413) -- e.g.
//!   Launch Preview while the game is open. `GOLDSRC_HOOKS_REMOTE=0` turns it
//!   off.
//! - `cvar_list`: every cvar's value, for Studio's setting values view, over
//!   `dodstudio-hl-<pid>-cvars` (issue #478); read on the engine's thread,
//!   changes nothing. Off with `GOLDSRC_HOOKS_REMOTE=0` too.
//! - `command_mask`: a command the log names shows no password's value
//!   (`rcon_password <hidden>`, #1955).
//! - `connect_guard`: refuse `connect`, `retry`, `reconnect` and `listen`
//!   while the DLL is loaded, since joining a VAC-secured server with it
//!   loaded is a ban risk (issue #451). `connect local` (`map`) still works;
//!   `GOLDSRC_HOOKS_ALLOW_CONNECT=1` turns it off.
//! - `map_model_guard`: leave out a map model that isn't loaded, which crashes
//!   the game in `client.dll` where DoD draws the map's models (issue #1495).
//! - `map_name_guard`: answer the spectator panel's question for the map's
//!   name with no map loaded, which crashes the game in `client.dll` when a
//!   demo ends by itself (issue #1965).
//! - `hud_sprite_guard`: skip a HUD sprite the game has already unloaded,
//!   which crashes it when a demo loads while an objective icon shows (issue
//!   #2480).
//! - `restart_guard`: refuse `_restart`, as a change of video mode ends in it:
//!   the engine would come back in the same process without this DLL and HLAE,
//!   or crash (issues #2353, #2354).
//! - `spec_mode_guard`: drop `spec_mode` while no map is loaded, where there
//!   is nothing to look at (issue #1965).
//! - `world_shaders`: the `ds_map_allow_shaders` cvar -- let the 25th
//!   Anniversary engine draw the world through `platform/gl_shaders` during
//!   demo playback, which its `sv_allow_shaders` gate otherwise forbids.
//! - `map_weather`: the `ds_map_weather` cvar -- rain or snow on any map,
//!   or none, by pointing the weather updater's type read at our own value
//!   (#1129).
//! - `map_wind`: the `ds_map_wind` cvar -- the wind that blows rain, snow
//!   and smoke, by pointing the particles' wind reads at our own vector.
//! - `map_cfgs`: the `ds_map_run_cfgs` cvar -- run
//!   `dodstudio_maps/all_maps.cfg` and `dodstudio_maps/<map>.cfg` before a
//!   demo's map loads, for per-map brightness and gamma, which a server's map
//!   cfgs would set but demo playback never runs.
//! - `map_light`: the `ds_map_apply_lighting` cvar -- multiply a map's baked
//!   lighting inside the boxes `dodstudio_maps/<map>_light.txt` lists, in
//!   the engine's copy, as the map loads (#1312).
//! - `map_text`: the `ds_hud_hide_map_text` cvar -- hide the text a map
//!   puts on screen itself (the anzio mortar warning, the round result), and
//!   pass DoD's own `HudText` prompts through (issue #287).
//! - `clan_text`: the `ds_hud_hide_clan_text` cvar -- hide all of DoD's
//!   clan-match text: the warm-up and ready rules, "Warmup Mode", the
//!   countdown and "MATCH IS LIVE!" (issue #608).
//! - `center_text`: the `ds_hud_hide_center_text` cvar -- drop every
//!   `TextMsg` the server sends to the middle of the screen (#677).
//! - `spectator_text`: the `ds_spec_hide_text` cvar -- hide the
//!   camera mode's name and the green "Press DUCK for Spectator Menu" when
//!   the view becomes a spectator camera (#677).
//! - `engine_center_print`: the `hw.dll` half of `ds_hud_hide_center_text`
//!   -- the engine's own `svc_centerprint`, per engine build (#677).
//! - `plugin_text`: the `ds_hud_hide_plugin_text` cvar -- hide
//!   server plugins' coloured HUD messages (`TE_TEXTMESSAGE`) by pointing one
//!   `hw.dll` call at a filter, per engine build (#677); `voice_menus` hides
//!   their menus under the same cvar (#342).
//! - `hw_call_site`: one `call rel32` in `hw.dll` found per engine build and
//!   rewritten while a setting is on (`engine_center_print`,
//!   `plugin_text`, `gun_fov`).
//! - `gun_fov`: the `ds_view_gun_fov` cvar -- the gun drawn at its own
//!   field of view while the world keeps the view's, by pointing
//!   `R_RenderView`'s call to `R_DrawViewModel` at a wrapper that swaps the
//!   projection, per engine build (#1407).
//! - `opengl`: the one `opengl32.dll` export lookup the modules that call
//!   GL themselves share.
//! - `hltv_messages`: the `ds_spec_hide_hltv_messages` cvar -- drop the
//!   HLTV proxy's on-screen text ("You're watching HLTV...") as it arrives,
//!   instead of patching it out of the demo (issue #30).
//! - `spectator_bars`: the `ds_spec_hide_bars` cvar -- hide the
//!   two dark bands a spectator sees and everything on them, on screen and
//!   without a capture running (issue #328). A filter on vgui2's `IPanel::PaintTraverse`;
//!   see `docs/goldsrc_spectator_bars.md`.
//! - `spectator_hud`: the `ds_spec_hud_below_bar` cvar -- while spectating,
//!   keeps the objectives, the objective timer, the kill feed and the minimap
//!   just below the spectator bar, or at the top as in a POV demo while the
//!   bar is hidden.
//!
//! The scoreboard/voice/crosshair/spectator_crosshair four are all in
//! `docs/goldsrc_hud_suppression.md`.
//!
//! See each module's docs for the full R&D reasoning.
//!
//! The settings are `ds_*` **cvars**, so they behave like any other
//! engine setting: `ds_spec_match_pov 1` from the console,
//! `+ds_spec_match_pov 1` on the launch line, or a line in any `.cfg` the
//! user execs. `commands/poll.rs` copies them into the runtime flags once per
//! frame, and `ds_debug_status` reports what each part is actually
//! doing rather than only what it is set to.
//!
//! The `GOLDSRC_HOOKS_SPEC_MATCH_POV` environment variable sets that cvar's
//! starting value, but the launch line is the better route: it is visible in
//! the command that started the session.

mod anim_fix;
mod batch;
mod batch_end;
mod behind_imports;
mod build_id;
mod capture_window_size;
mod center_text;
mod chat_position;
mod clan_text;
mod clip_log;
mod cmd_list;
mod command_mask;
mod commands;
mod connect_guard;
mod console_tokens;
mod crash;
mod crash_dump;
mod crash_test;
mod crosshair;
mod crosshair_gap;
mod crosshair_outline;
mod crosshair_scale;
mod cvar_defaults;
mod cvar_list;
mod data_folder;
mod deathmsg;
mod debug;
mod debug_texture;
mod decals;
mod demo_bar_progress;
mod demo_check;
mod demo_console_keys;
mod demo_damage;
mod demo_directory_reset;
mod demo_file;
mod demo_list_folders;
mod demo_locate;
mod demo_old_updates;
mod demo_other_drives;
mod demo_player_file;
mod demo_reload;
mod demo_rosters;
mod demo_scope;
mod demo_seek;
mod demoplayer_dict_cache;
mod detail_cache;
mod detour;
mod engine;
mod engine_buttons;
mod engine_center_print;
mod env_models;
mod events;
mod ex_interp;
mod fast_load;
mod filtered_commands;
mod fire_sounds;
mod folder_counts;
mod forcehltv_camera;
mod forcehltv_now;
mod frame_esc;
mod frame_times;
mod game_dir_check;
mod game_folder;
mod gl_zoom;
mod gun_fov;
mod gun_log;
mod hand_signals;
mod hang;
mod headshot_sound;
mod hide_asset;
mod hint_panel;
mod hlae_window;
mod hltv_fov;
mod hltv_messages;
mod hltv_print_fix;
mod hud_sprite_edges;
mod hud_sprite_guard;
mod hud_sprite_lod;
mod hud_sprites;
mod hudelement;
mod hull_trace_guard;
mod hw_call_site;
mod lightmap_gamma;
mod lightmap_rebuild;
mod list_panel;
mod lookahead;
mod map_cfgs;
mod map_file_leak;
mod map_light;
mod map_model_guard;
mod map_name_guard;
mod map_old_build;
mod map_sounds;
mod map_text;
mod map_weather;
mod map_wind;
mod mg_reload_hint;
mod minidump;
mod missing_shots;
mod msglog;
mod nameplates;
mod names;
mod objicons;
mod old_name_notice;
mod old_names;
mod old_protocol;
mod opengl;
mod other_desktop;
mod overview_hd;
mod overview_map;
mod overview_marker;
mod overview_players;
mod overview_speaker;
mod own_blood;
#[cfg(test)]
mod own_process;
mod panic_log;
mod particle_hide;
mod patch;
mod pe;
mod pipe_security;
mod pipe_server;
#[cfg(test)]
mod pipe_squatter;
mod playback_jump;
mod player_crosshair;
mod player_info;
mod player_names;
mod player_overrides;
mod player_table;
mod plugin_text;
mod plural;
mod pmove_guard;
mod position;
mod pov_crosshair_gap;
mod pov_live_bob;
mod pov_map_keys;
mod pov_recorder_shots;
mod remote;
mod restart_guard;
mod review;
mod review_ask;
mod review_form;
mod review_header;
mod review_in_player;
mod review_key_places;
mod review_keys;
mod review_load;
mod review_lock;
mod review_progress;
mod review_queue_file;
mod review_speed;
mod run_in_background;
mod scan;
mod schedule;
mod scoreboard;
mod screen_effects;
mod server_query;
mod setting;
mod settings_tab;
mod spec_mode_guard;
mod spec_xray;
mod spectator_bars;
mod spectator_buttons;
mod spectator_chase_pvs;
mod spectator_crosshair;
mod spectator_crosshair_gap;
mod spectator_deathcam;
mod spectator_eye;
mod spectator_follow;
mod spectator_grenade;
mod spectator_gun;
mod spectator_hud;
mod spectator_input_gate;
mod spectator_stuck_pitch;
mod spectator_target;
mod spectator_text;
mod spray;
mod spray_hltv;
mod spray_lambda;
mod sprite_blend;
mod stair_smoothing;
mod steam_id;
mod strafe_twitch;
mod streaks;
mod studio_draw;
mod studio_panel;
mod studio_pipe;
mod teammate_info;
mod tempent_fix;
mod texture_hires;
mod threads;
mod view_override;
mod voice;
mod voice_menus;
mod weapon_list;
mod window_layout;
mod world_shaders;

use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::{BOOL, HINSTANCE, TRUE};
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows_sys::Win32::System::Threading::{CreateThread, Sleep};

/// Reads a `GOLDSRC_HOOKS_*` flag, falling back to `default` when unset.
///
/// An explicit "0" always wins, so a fix that defaults on can still be turned
/// off without a rebuild.
fn env_flag(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(value) => value.trim() == "1",
        Err(_) => default,
    }
}

/// Reads a `GOLDSRC_HOOKS_*` iteration number, falling back to `default`.
///
/// Out of range is clamped rather than refused, so a value left over from an
/// older setting with more steps still means on. Unparseable reads as off,
/// which is the safe way to land.
fn env_level(name: &str, default: i32) -> i32 {
    match std::env::var(name) {
        Ok(value) => value.trim().parse::<i32>().unwrap_or(0),
        Err(_) => default,
    }
    .clamp(anim_fix::LEVEL_OFF, anim_fix::LEVEL_MAX)
}

/// Matching POV starts **off**: it changes what an HLTV demo looks like, and
/// Studio changes nothing about a demo's look unless asked (#1770).
/// `ds_spec_match_pov 1` turns it on, and `GOLDSRC_HOOKS_SPEC_MATCH_POV=1`
/// starts it on. The value lands in
/// `anim_fix::LEVEL`, which `commands/install.rs` hands the engine as the cvar's
/// default, and the cvar then drives every part.
const SPEC_MATCH_POV_DEFAULT: i32 = anim_fix::LEVEL_OFF;

/// The level Match POV starts the session at: the environment variable's, or
/// [`SPEC_MATCH_POV_DEFAULT`]. Its own function so a test covers the value
/// `worker_thread` stores, not only the constant.
fn spec_match_pov_start() -> i32 {
    env_level("GOLDSRC_HOOKS_SPEC_MATCH_POV", SPEC_MATCH_POV_DEFAULT)
}

/// Whether to install `texture_hires` at startup: see
/// `texture_hires::starts_on`. Off, `ds_hd_enabled 1` can still install it
/// later in the session.
static TEXTURE_HIRES_ENABLED: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn worker_thread(_lp_param: *mut std::ffi::c_void) -> u32 {
    // Both before the game opens its window.
    other_desktop::guard_pointer_if_other();
    hlae_window::start_behind_if_asked();
    // First, so the file is there before GameUI reads the main menu.
    if env_flag("GOLDSRC_HOOKS_GAME_MENU", true) {
        studio_panel::write_game_menu();
    }
    anim_fix::LEVEL.store(spec_match_pov_start(), Ordering::Relaxed);
    // The environment switches below that sit beside a `ds_` cvar only take
    // the fix out of the session for a diagnosis: the cvar is the
    // player's switch (#1822).
    lightmap_gamma::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_LIGHTMAP_GAMMA", true),
        Ordering::Relaxed,
    );
    lightmap_rebuild::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_LIGHTMAP_REBUILD", true),
        Ordering::Relaxed,
    );
    // A crash fix rather than a capture setting, so on unless asked not to.
    tempent_fix::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_TEMPENT_FIX", true),
        Ordering::Relaxed,
    );
    // Only frees memory the game never uses again, so on unless asked not to.
    map_file_leak::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_MAP_FILE_LEAK_FIX", true),
        Ordering::Relaxed,
    );
    // A crash fix rather than a capture setting, so on unless asked not to.
    hud_sprite_guard::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_HUD_SPRITE_GUARD", true),
        Ordering::Relaxed,
    );
    hull_trace_guard::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_HULL_TRACE_GUARD", true),
        Ordering::Relaxed,
    );
    // A crash fix rather than a capture setting, so on unless asked not to.
    hltv_print_fix::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_HLTV_PRINT_FIX", true),
        Ordering::Relaxed,
    );
    // Only reads, when a demo has already stopped on a damaged frame, so on
    // unless asked not to.
    demo_damage::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_DEMO_DAMAGE", true),
        Ordering::Relaxed,
    );
    // Only empties a cache the demo player rebuilds, so on unless asked not to.
    demoplayer_dict_cache::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_DEMOPLAYER_CACHE_FIX", true),
        Ordering::Relaxed,
    );
    // Only zeroes a count the read overwrites unless the demo has no
    // directory, so on unless asked not to.
    demo_directory_reset::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_DEMO_DIRECTORY_RESET", true),
        Ordering::Relaxed,
    );
    // Changes only a demo recorded through such a stall, one with a packet
    // short of entities, and Studio's repaired copies, so on unless asked not
    // to.
    demo_old_updates::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_DEMO_OLD_UPDATES", true),
        Ordering::Relaxed,
    );
    // `ds_spec_fix_chase_culling` decides; see the comment above.
    spectator_chase_pvs::ENABLED
        .store(env_flag("GOLDSRC_HOOKS_CHASE_PVS", true), Ordering::Relaxed);
    // Restores the pre-Anniversary behaviour on the Anniversary build and
    // does nothing on the pre-Anniversary one, so on unless asked not to.
    frame_esc::ENABLED.store(env_flag("GOLDSRC_HOOKS_FRAME_ESC", true), Ordering::Relaxed);
    // Only acts on commands a window would otherwise drop, so on unless asked
    // not to.
    engine_buttons::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_ENGINE_BUTTONS", true),
        Ordering::Relaxed,
    );
    // Both of its jobs; `ds_map_fix_forcehltv_models` decides on the first.
    env_models::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_ENV_MODELS", true),
        Ordering::Relaxed,
    );
    // Only stops another player's state steering the viewer's camera, so on
    // unless asked not to.
    forcehltv_camera::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_FORCEHLTV_CAMERA", true),
        Ordering::Relaxed,
    );
    // A crash fix, so on unless asked not to.
    map_model_guard::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_MAP_MODEL_GUARD", true),
        Ordering::Relaxed,
    );
    // A crash fix, so on unless asked not to.
    map_name_guard::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_MAP_NAME_GUARD", true),
        Ordering::Relaxed,
    );
    // A crash fix, so on unless asked not to.
    pmove_guard::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_PMOVE_GUARD", true),
        Ordering::Relaxed,
    );
    // `ds_view_fix_dark_sprites` decides; see the comment above.
    sprite_blend::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_SPRITEBLEND_FIX", true),
        Ordering::Relaxed,
    );
    // Makes a POV demo's keys behave as an HLTV demo's already do, so on
    // unless asked not to.
    demo_console_keys::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_DEMO_CONSOLE_KEYS", true),
        Ordering::Relaxed,
    );
    // `ds_hud_ignore_pov_map_keys` decides; see the comment above.
    pov_map_keys::ENABLED.store(
        env_flag("GOLDSRC_HOOKS_POV_MAP_KEYS", true),
        Ordering::Relaxed,
    );
    // Only this user's own processes can reach the pipe, and only a game
    // Studio launched has it, so on unless asked not to.
    remote::ENABLED.store(env_flag("GOLDSRC_HOOKS_REMOTE", true), Ordering::Relaxed);
    // VAC safety (#451), so on unless asked not to.
    connect_guard::ENABLED.store(
        !connect_guard::allowed_by_env(std::env::var(connect_guard::ALLOW_ENV).ok().as_deref()),
        Ordering::Relaxed,
    );
    // Studio falls back to qconsole.log without it, so on unless asked not to.
    events::ENABLED.store(env_flag("GOLDSRC_HOOKS_EVENTS", true), Ordering::Relaxed);
    // HD textures: on when there's a dodstudio_hd folder to load from (in
    // dod_addon, or dod for an install from before #415),
    // unless GOLDSRC_HOOKS_TEXTURE_HIRES says otherwise (see
    // texture_hires::starts_on for why startup decides). `ds_hd_enabled` turns
    // it on and off in game.
    let hd = texture_hires::starts_on();
    TEXTURE_HIRES_ENABLED.store(hd, Ordering::Relaxed);
    texture_hires::set_enabled(hd);

    unsafe { debug::new_session_separator() };
    unsafe { debug::report("goldsrc-hooks worker thread started") };
    unsafe { debug::report(&format!("goldsrc-hooks build {}", build_id::ID)) };
    data_folder::report_in_use();

    // Matching POV defaults to OFF, so a session where the hooks all install
    // correctly but nothing visibly changes is the expected outcome of simply
    // not having turned it on. Log the starting state so that case is obvious
    // from the log rather than mistaken for a broken hook.
    unsafe {
        debug::report(&format!(
            "goldsrc-hooks: starting state -- {}: {} ({}) (GOLDSRC_HOOKS_SPEC_MATCH_POV sets the default; the cvar toggles it live)",
            names::SPEC_MATCH_POV,
            anim_fix::level(),
            anim_fix::level_description(anim_fix::level()),
        ))
    };

    // Before anything else hooks anything: GoldSrc swallows its own
    // unhandled exceptions and exits without a dump or an event-log entry,
    // so without this a crash in an engine-thread callback is untraceable.
    crash::install();
    // The abort that follows a panic skips that handler: log the panic itself.
    panic_log::install();

    // Registered before install() so there's no window in which Initialize
    // could fire before the callback exists.
    engine::set_on_engine_ready(install_fixes);

    // Hooks hw.dll's LoadLibraryA and GetProcAddress imports, so we see
    // client.dll load and can substitute our own entry points as the engine
    // resolves it -- see engine.rs's module docs for the full mechanism and
    // why patching client.dll's export table does nothing.
    engine::install();

    // Nothing left to do but report if the fixes never activated. pEngfuncs
    // arrives when the engine calls client.dll's Initialize during normal
    // startup, and `install_fixes` runs from there, on the engine's thread.
    let mut waited = 0u32;
    while engine::engfuncs().is_none() {
        if waited >= 30_000 {
            unsafe {
                debug::report(
                    "goldsrc-hooks: timed out waiting for client.dll's Initialize to run; fixes not installed this session",
                )
            };
            return 0;
        }
        unsafe { Sleep(50) };
        waited += 50;
    }

    0
}

/// Runs on the engine's own thread, once `client.dll`'s `Initialize` has
/// returned and `pEngfuncs` is live -- see `engine::set_on_engine_ready` for
/// why this must not run from the worker thread.
fn install_fixes() {
    unsafe { debug::report("goldsrc-hooks: engfuncs captured, installing fixes") };
    fire_sounds::install();

    // anim_fix additionally needs engine_studio, captured when the engine
    // calls HUD_GetStudioModelInterface; install() itself only registers the
    // per-frame callback, which re-checks that availability on every call, so
    // it's safe to install even if that capture hasn't landed yet.
    anim_fix::install();

    // The ds_* console surface. ds_spec_match_pov drives the same
    // flag the env var above set as its starting value.
    commands::install();

    // hw.dll, once; before lightmap_gamma, whose detour overwrites the start
    // of the function this one's signature finds.
    lightmap_rebuild::install();
    // hw.dll, once; before the first map loads, which is the one it's for.
    lightmap_gamma::install();

    // Studio's console commands can only run once the engine's function
    // table is live, which is now.
    remote::start();
    // Studio's setting values view (#478) asks over a pipe of its own.
    cvar_list::start();

    // Also re-runs if client.dll is ever loaded again: install() compares the
    // module base and patches the new copy.
    tempent_fix::install();
    // Only once ds_map_hide_asset has been used this session; then a
    // reloaded client.dll is patched again.
    particle_hide::reinstall_if_used();
    // hw.dll is loaded for the whole session, so once is enough.
    hull_trace_guard::install();
    // hw.dll, once; before the first demo, whose text it prints (#1851).
    hltv_print_fix::install();
    // hw.dll, once; before the first demo, which is the one it may catch.
    demo_damage::install();
    // Before any map loads; looks at the code itself, so a reloaded
    // client.dll gets it again.
    map_model_guard::install();
    // Before any map loads; asks the entry itself, so a reloaded client.dll
    // gets it again.
    map_name_guard::install();
    // Before any map loads, so before the first demo's InitHUD.
    pmove_guard::install();
    // Before any map loads, so before the first HUD sprite is uploaded.
    sprite_blend::install();
    // Before the first demo's svc_serverinfo; does nothing in `dod`.
    game_dir_check::install();
    // Before any demo plays; the console commands are registered by now.
    demo_console_keys::install();

    if TEXTURE_HIRES_ENABLED.load(Ordering::Relaxed) {
        match texture_hires::install() {
            Ok(()) => unsafe {
                debug::report("goldsrc-hooks: texture_hires hook installed (HD textures on)")
            },
            Err(why) => unsafe {
                debug::report(&format!(
                    "goldsrc-hooks: texture_hires hook not installed -- {why}"
                ))
            },
        }
    }
}

/// # Safety
///
/// Only ever called by the Windows loader itself, per the standard `DllMain`
/// contract -- never call this directly.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(
    _hinst: HINSTANCE,
    reason: u32,
    _reserved: *mut std::ffi::c_void,
) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        // Do as little as possible directly in DllMain (loader-lock rules --
        // no LoadLibrary, no waiting, ideally no allocation). Hand off to a
        // worker thread immediately instead.
        unsafe {
            CreateThread(
                std::ptr::null(),
                0,
                Some(worker_thread),
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
            );
        }
    }
    TRUE
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Match POV changes an HLTV demo's look, so it starts off unless the
    /// environment asks for it (#1770).
    #[test]
    fn match_pov_starts_off_without_the_environment_variable() {
        assert!(
            std::env::var_os("GOLDSRC_HOOKS_SPEC_MATCH_POV").is_none(),
            "unset GOLDSRC_HOOKS_SPEC_MATCH_POV to run this test"
        );
        assert_eq!(spec_match_pov_start(), anim_fix::LEVEL_OFF);
    }

    /// Read from the source, as the test below does and for the same reason:
    /// the game's desktop is looked up before the start-up watch, which hooks
    /// the modules that take part.
    #[test]
    fn the_worker_thread_looks_up_the_desktop_first() {
        let source = include_str!("lib.rs");
        let worker = source.split("fn worker_thread(").nth(1).unwrap();
        let desktop = worker.find("other_desktop::guard_pointer_if_other();");
        let behind = worker.find("hlae_window::start_behind_if_asked();");
        assert!(desktop.is_some() && desktop < behind);
    }

    /// `worker_thread` is not callable from a test, so its source is read:
    /// the level it stores is [`spec_match_pov_start`]'s, which the test above
    /// pins (#1770's review: a use site put back to `LEVEL_MAX` passed every
    /// test).
    #[test]
    fn the_worker_thread_starts_match_pov_from_the_tested_function() {
        let whole: String = include_str!("lib.rs")
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        // Up to this module, which names the same text.
        let source = whole.split("#[cfg(test)]modtests{").next().unwrap();
        assert!(source.contains("anim_fix::LEVEL.store(spec_match_pov_start(),"));
        assert_eq!(
            source.matches("anim_fix::LEVEL.store(").count(),
            1,
            "Match POV's level is stored once at start, from spec_match_pov_start"
        );
    }
}
