# goldsrc-hooks

Standalone companion DLL for DoD 1.3 GoldSrc capture sessions. Injected into
`hl.exe` alongside (not instead of) HLAE's own hook DLL -- see `src/lib.rs`
for why this doesn't need HLAE's build toolchain or any DoD-specific
reverse-engineering. For every `ds_*` cvar/command in one scannable
table, see [`docs/dodstudio_commands.md`](../docs/dodstudio_commands.md)
instead of the list below.

Folder names below (`dod`, `dod_addon`, `dod_downloads`) are the defaults.
The DLL reads the game folder from the game's own `-game <folder>` (Studio's
Game Folder setting, #402; `src/game_folder.rs`), so under `-game dod_movies`
they are `dod_movies`, `dod_movies_addon` and `dod_movies_downloads`.

**Match POV** (`ds_spec_match_pov 1`, off by default, #1770;
`GOLDSRC_HOOKS_SPEC_MATCH_POV=1` starts a session with it on): one switch for
making a spectated first-person view look like the player's own recording.
Four things come on together, and anything else of that kind joins this
switch rather than adding a command:

- **Viewmodel animations**: the first-person weapon fires, reloads and draws,
  the MG42/MG34/BAR/Bren use the right bipod family, and grenades play the pin
  pull, the throw, and the catch and wind-up of a primed one. A demo recorded
  by a spectator's client on an HLTV proxy also holds that client's own resets
  of the gun to idle, which would cut those animations short, and match POV
  drops them (#1768, #2042; its cvar `ds_spec_skip_recorded_gun_resets` is
  `1` by default and read only while match POV drives the view, so `0` only
  brings the resets back for a diagnosis) (in a POV demo forced to HLTV, only while the view
  is on someone other than its recorder). See
  `docs/goldsrc_hltv_animation_fix.md`.
- **Spectator crosshair**: drawn from `sprites/customXHair.spr`, using the same
  tile `cl_xhair_style` gives the POV view (for style 0, POV's red crosshair,
  its gap following the watched player), instead of DoD's hardcoded 24x24
  tile of `crosshairs.spr`, and hidden when the player's own would be while
  playing: sprinting, in the air after a jump, going prone or getting up,
  crawling, on a ladder, reloading, just after a weapon switch, cycling a bolt
  rifle, holding a knife, spade or sniper rifle, or a machine gun that is not
  deployed. Loses to `ds_hud_hide_crosshair`, which stubs the whole
  function. See `docs/goldsrc_crosshair.md` section 2.
- **Eye height**: the camera drops to the ground when the spectated player
  goes prone. The game's in-eye camera has no prone case and leaves it at
  crouch height. Into a crouch it eases down over the 0.4 s their own view
  takes and ends when theirs does, where the game drops it four times faster
  and 0.4 s later (#1144). Starting with their view takes knowing the crouch
  is coming, so a thread of its own reads the demo file ahead of playback
  (`src/lookahead.rs`, #1154). See `docs/goldsrc_spectator_camera.md`.
- **Gun lowering**: the gun drops off the bottom of the screen while the
  spectated player sprints, jumps, goes prone or gets up, crawls or climbs a
  ladder, as their own does (DoD's `DoDGunGoOnOffScreen`, which skips itself
  while spectating). Same speed as a typical POV recording, whatever the
  capture rate: 55 steps down and 19 back at 200 steps a second, 0.28 s
  and 0.09 s (#704). A sprint let go while running off an edge brings it
  back up as theirs does, read ahead in the demo file too (#1154). See
  `src/spectator_gun.rs`.

**Missing gunshots** (`ds_sound_restore_gunshots 1`, off by default, #1822; its own
switch since #1036, because POV demos lose them too): an HLTV demo has no fire
event for about 60% of the rounds fired in some recordings, and a POV demo for
about 1 in 7 of the other players' rounds, so they play with no sound, flash
or impact. Each one still restarts the shooter's body animation; this finds
them there and calls the weapon's own event handler. The POV recorder's own
shots that their game never predicted are found from the clip count the server
sends them instead (#1029). See `docs/goldsrc_hltv_missing_gunshots.md`.

Plus these control surfaces, always available and doing nothing until used
(not every module is listed; [`docs/dodstudio_commands.md`](../docs/dodstudio_commands.md)
is the complete list):

- **Death notices** (`ds_hud_deathmsg`): raises DoD's hard-coded four-line
  cap on the kill feed, moves it down the screen, hides frags involving chosen
  players (by slot, SteamID or `self`), injects one by hand, or draws the
  names in a Windows font of your choice, live (`font "Verdana" 28 bold
  shadow`: the names go through the engine's vgui2 surface with a font handle
  the hook owns; `src/deathmsg/font.rs`, #562), or draws the weapon icons
  bigger with the lines spaced to match (`scale 2`: the game's own sprite
  draw under a scaled modelview, its rect table swapped for a scaled copy;
  `src/deathmsg/scale.rs`, #728). HLAE's `mirv_deathmsg` supports only
  `cstrike` and `tfc`, so none of it works for DoD -- see
  `docs/goldsrc_death_notices.md`.
- **Message log** (`ds_debug_msglog <name>... | all | clear`): dumps chosen
  DoD user messages and their payloads to the log file, forwarded to the game
  untouched -- a way to see what the client actually receives, in session,
  instead of reconstructing it from a demo parse. See the module doc in
  `src/msglog.rs`.
- **Rename a player** (`ds_player_change_name add id <slot | SteamID | self>
  [in <demo>,...] to <name>`, with `list`, `remove <n>` and `clear`): the new
  name shows everywhere the old one did during playback -- kill feed (up to 63
  characters), scoreboard, chat, join lines -- through a detour of
  client.dll's `pfnGetPlayerInfo` (#1021). See `docs/dodstudio_commands.md`.
- **Hide an asset** (`ds_map_hide_asset add <model-path>...`, with
  `list`, `del` and `clear`): suppresses specific world entities by model path
  (e.g. `sprites/mapsprites/flames.spr`, a prop's `.mdl`) -- an allow-list,
  not a blanket toggle, since most map sprites are meaningful (smoke, fire,
  tracers). `ds_debug_status` says whether each path has matched
  anything this session, so a typo shows. Not every sprite-looking element
  qualifies: several DoD draws itself as an ordinary 2D HUD element (the
  crosshair, the capture-area icon) rather than a world-placed entity, and
  those never reach this command regardless of spelling --
  `ds_hud_hide_crosshair` and the HUD's own sprite names (below) reach those instead.
  Hooks `HUD_AddEntity`, a `cldll_func_t` slot `src/engine/client_exports.rs` didn't previously
  use. See the module doc in `src/hide_asset.rs`.
- **Scoreboard** (`ds_hud_hide_scoreboard 1`): stops a POV demo's recorded TAB
  presses from putting the scoreboard over the shot. The demo replays
  `+showscores` exactly as the player typed it; this blocks the command rather
  than editing `dod/resource/ui/ScoreBoard.res` -- see
  `docs/goldsrc_scoreboard.md`.
- **Voice commands** (`ds_sound_mute_voice_commands 1`): silences "fire in the
  hole!" and the rest, without overwriting the game's own `player/us*.wav`,
  `player/brit*.wav` and `player/ger*.wav`. Subtitles and speaker icons still
  show -- see `docs/goldsrc_hud_suppression.md`.
- **Victory music and capture announcements** (`ds_sound_mute_victory_music 1`,
  `ds_sound_mute_flag_capture 1`, each on its own): silence the music a map
  plays when a team wins the round, and the point-captured announcements
  (also the objective-secured ones, like dod_escape's). Both are map sounds
  the server sends, so three `svc_` call sites into `S_Start*Sound` are
  redirected and a sound is dropped by name: the names each map's own entities
  give it, read from the engine's copy as the map loads (`dod::map_sounds`,
  the rules the demo patcher uses), plus two lists surveyed over the installed
  maps (`native/examples/map_sound_table.rs`). See the module doc in
  `src/map_sounds.rs` (#284).
- **Headshots heard farther away** (`ds_sound_headshot_farther 1`): the headshot
  sound (`player/helmet_hit.wav`) fades half as fast with distance. DoD's
  client plays it from its `bodydamage` event through `EV_PlaySound`, so the
  `fire_sounds` hook halves its attenuation. With
  `ds_sound_headshot_pov_farther 1` only the POV player's headshots do: the
  kill's `DeathMsg` names the shooter (#1353). `ds_sound_headshot_louder 1-3`
  plays a louder copy instead (and `ds_sound_headshot_pov_louder 1` only
  for the POV player), which Studio writes into
  `dod_addon\sound\dodstudio\` at every launch from the install's own sound
  (`native/src/headshot_louder.rs`). See `src/headshot_sound.rs`.
- **Crosshair** (`ds_hud_hide_crosshair 1`): hides the crosshair and makes it stay
  hidden, which the stock `crosshair` cvar cannot do -- `CHud::Redraw` forces
  that value back every frame. Same doc.
- **Spectator lock** (`ds_spec_lock 1`): in an HLTV demo the camera
  stays on the player being watched when they die; the game otherwise moves to
  the next player four seconds later. One byte in `client.dll`'s own death
  switch. See `docs/goldsrc_spectator_camera.md`.
- **High-quality overviews:** when `overviews/<map>_hd.tga` sits beside the
  overview the game loads (in `dod_addon` with `-addons`, or `dod`), its tiles
  replace the game's 128x128 ones: 4096x3072 gives 512x512 tiles. The
  Overviews page writes it. See `src/overview_hd.rs`.
- **Death cam** (`ds_spec_deathcam 1`): when the spectated player dies,
  the camera pulls back from their body and turns to the killer for 2.4 s, as
  their own recording shows, then returns to their eyes. DoD's own `V_GetDeathCam`,
  which `V_CalcRefdef` never reaches for a spectator. A movie wants it, a
  shoutcast does not, so it is not part of `spec_match_pov`. See
  `docs/goldsrc_spectator_camera.md`.
- **Grenade camera** (`ds_spec_grenade_cam`): the view rides a thrown
  grenade from its first throw to its blast, through every hand that picks it
  up on the way. `1` the watched player's next one, `2` anyone's, or a
  player's name or `#number`. No code patch of its own: it uses `map_sounds`'
  hook on the server's sounds and `studio_draw`'s on the model parts. See
  `docs/goldsrc_spectator_camera.md`.
- **Model flicker fix** (`ds_player_fix_model_flicker`, on by default as a
  fault fix, #2042): in
  an HLTV demo under `viewdemo` above the packet rate, the client clock steps
  back about 1 ms on some frames, and a strafing player's model turns round
  for that frame, so the upper body flickers. This draws each player model at
  the last place it was shown until the clock catches up (#927), unless it
  moved too far from there for a step back (a seek: #1827). A bug in how
  the game draws, not a difference in what HLTV records, so it is not part of
  `spec_match_pov`. See `src/strafe_twitch.rs`.
- **Overview map icons** (`ds_hud_overview_players 0-4`): which players the
  overview map shows -- the game's own (the watched player's team), everyone,
  the other team, only the player being watched, or nobody. A detour on the
  map's one team test in `client.dll`; see `src/overview_players.rs`.
- **Sniper scope in demos** (`ds_hud_show_scope 1`, off by default, #1770): the game turns
  the scope off for demo playback; this turns it back on, so a POV demo shows
  it whenever the recorder zoomed, and in-eye it is the watched player's rifle
  rather than the Springfield DoD always picks there. Two one-byte patches in
  `CHudScope::DrawTriApiScope`; see `src/demo_scope.rs` (#307). Outside the
  scope's frame the screen is black at any FOV (`gl_widescreen_yfov 1`,
  `mirv_fov`), in demos only; see `src/demo_scope/fill.rs` (#799).
- **Names and health bars over players** (`ds_spec_show_player_info`: 1
  name, 2 health bar, 3 both): while an HLTV demo plays (not POV), a
  name and/or a health bar over each player the game draws, from the record
  `client.dll` keeps per player (`g_PlayerExtraInfo`, `src/player_info.rs`).
  A prototype (#1130); see `src/nameplates.rs` and
  `docs/goldsrc_player_info.md`.
- **Spectator target** (`ds_spec_target <player>`): puts the camera on
  a player by number, the one `ds_hud_deathmsg players` lists. Same doc.
- **Spectator bars** (`ds_spec_hide_bars 1`): hides the two dark
  bands across the top and bottom of the screen while spectating, and the
  text and menu row on them, on screen and with no capture running, which
  HLAE's `mirv_movie_hidepanels` cannot do. A filter on vgui2's
  `IPanel::PaintTraverse`; see
  `src/spectator_bars.rs` and `docs/goldsrc_spectator_bars.md`.
- **Hand signals** (`ds_player_hide_hand_signals 1`): stops players miming their
  voice commands -- the nod, the point, the wave. Replaces any `hs_*` body
  sequence with that player's last ordinary one, for everyone in view, not just
  the spectated player. `ds_sound_mute_voice_commands` does not cover this:
  `client.dll` has no `hs_` string at all, because the sequence is replicated
  entity state. See `docs/goldsrc_hltv_animation_fix.md` section 12.
- **Map text** (`ds_hud_hide_map_text 1`): hides the text a map puts on
  screen itself -- the `dod_anzio` mortar warning, the round result -- and
  nothing else. It all arrives as the `HudText` user message, which DoD's own
  clan-match prompts share, so a message is dropped only when its token is a
  `message` the loaded map's own entities declare (read from the map's BSP once
  per level). Same prepend/forward hook as `ds_hud_deathmsg`; nothing is
  patched. See the module doc in `src/map_text.rs` (issue #287).
- **Old map builds** (`ds_map_fix_old_build`, on by default as a fault fix,
  #2042): a demo
  (in practice an HLTV one) recorded on an older build of its map draws each
  brush entity with the piece of today's map its spawn bounds fit, and hides
  one that fits none, instead of black boxes over triggers and solid water
  where the map's pieces were renumbered. Demo playback only, POV and HLTV
  alike; live play is never changed, and a demo on the map's own build is
  left as it is: nothing changes unless at least two entities fit a piece at
  another number. Decided once per demo from the engine's own copy of the map
  and the demo's baselines, and applied in `HUD_AddEntity` by setting the
  entity's model each frame; no code is patched. Only drawing changes: the
  chase camera and the client's traces still collide with the demo's pieces.
  The hook log counts what it did per demo. See `src/map_old_build.rs` and
  `dod/src/brush_pieces.rs` (#1540).
- **HLTV text** (`ds_spec_hide_hltv_messages 1`): drops the text an HLTV
  proxy puts on screen during playback -- "You're watching HLTV. Visit
  www.valvesoftware.com", about once a minute, and a proxy operator's own
  `msg` lines -- so an HLTV demo needs no patched copy. Hooks
  `HUD_DirectorMessage` (`cldll_func_t` slot 38) and drops only
  `DRC_CMD_MESSAGE` (6); the pipeline's highlight labels (`DRC_CMD_STUFFTEXT`)
  and the camera commands pass through. Both builds. See `src/hltv_messages.rs`.
- **Overview map** (`ds_hud_overview_layout <full|mini> <x> <y> <w> <h>`): places
  and sizes DoD's overview map, so the big one can be a corner inset instead of
  something that has to be off. The rects are cached in `gHUD` rather than
  recomputed per frame, so this is four dword writes, re-asserted each frame
  because `VidInit` recomputes them. `ds_hud_overview_layout` with no arguments
  lists both and what the engine currently has; `default` releases them.
  Note the kill feed and objective icons take their y from the full map's
  bounds.
- **Interpolation ceiling** (`ds_demo_ex_interp_max <ms>`): raises the engine's
  clamp on `ex_interp` above its 100 ms ceiling, for smoother entity motion
  between snapshots. `ex_interp` is engine-managed -- a per-frame clamp writes
  the value back through `Cvar_Set` -- so setting the cvar by hand does not
  stay. `cl_updaterate` still sets the floor. See `docs/goldsrc_ex_interp.md`.
- **Clear decals** (`ds_map_clear_decals`): empties the engine's 4096-slot
  decal pool on command, unlinking each decal from its surface first the way
  the engine's own remove functions do. Nothing to do with `r_decals`, which
  bounds a rotating index and evicts nothing. Pre-Anniversary `hw.dll` only,
  and it says so loudly on any other engine -- see `docs/goldsrc_decals.md`.
- **Console commands from window buttons** (on by default): a button added
  to any GameUI window in build mode (Ctrl+Shift+Alt+B) whose command is
  `engine <console command>` runs it, as the ESC menu's `GameMenu.res`
  entries already do. Stock, the window drops it: vgui2's
  `Panel::OnCommand` is empty here, unlike Source's. One redirected call at
  the end of `Frame::OnCommand`; `GOLDSRC_HOOKS_ENGINE_BUTTONS=0` turns it
  off. See `src/engine_buttons.rs`.
- **Seek** (`ds_demo_seek_to <seconds>`, `ds_demo_seek_by <seconds>`):
  jumps `viewdemo` playback to a time, the way the demo editor's Goto does,
  through `DemoPlayer.dll`'s own `IDemoPlayer`. A forward jump normally runs
  every director event and console command it skips, all at once;
  `ds_demo_seek_skip_between 1` lands clean instead. Refuses while the demo
  is still loading. Both builds; see `docs/goldsrc_viewdemo.md`.
- **Folders in the Load Demo window** (`ds_ui_demo_list_folders 1`): the
  window lists `../` and each subfolder as well as the demos, and Load (or a
  double-click) on a folder opens it. Each demo row is its path from `dod/`,
  which is what `viewdemo` takes. Two vftable swaps -- the file system's
  `Find*` for the window's own `"*.dem"` call, and the window's `OnCommand`
  -- on both builds; off, the list is stock. The DoD Studio window's Demos
  tab borrows the same window's list, so it browses folders too, and lists
  again when the setting changes; there a folder row says Folder and how many
  demos sit directly in it. Only what is really under `dod/` is listed, not
  the other folders the game's file system merges in (`valve/`, the install
  folder's). On by default; a Settings-tab box turns it off. See
  `src/demo_list_folders.rs`. Since #779 `dod/`'s list in the game's Load
  Demo window also has a row per drive, a drive's folders are listed
  straight from the disk, and the Demos
  tab has Back, Forward and Up (above a drive is This PC,
  every drive as one list, where Up greys out) and a Go to dropdown: the
  game folder, Studio's analysed demos (every demo in its analyzer cache as
  one list, with the tab's filters on it), This PC, each drive, Studio's demo folders
  (from its settings.json) and the folders visited lately; the folder shown
  is remembered between sessions. Each row has an icon (up, folder, drive, POV or HLTV demo) in a
  first image column, drawn from pictures in the DLL through the list's own
  image list; see `src/studio_panel/hook/list_icons.rs`.
- **Demos on another drive** (`ds_demo_other_drives 1`): `viewdemo`
  and `playdemo` open a demo by its full path, `viewdemo "D:/folder/demo"`,
  which the game alone cannot (its file system only tries each search path
  plus the name, and the Anniversary build asserts on the `:`). A swap of
  the file system's `Open` slot: the drive's root becomes a search path the
  first time it is named, under the hook's own path ID, and the rest of the
  path is opened under it. On by default. See `src/demo_other_drives.rs`
  and `docs/goldsrc_viewdemo.md` (#776).
- **Window layout** (`ds_ui_resizable_windows 1`,
  `ds_ui_remember_layout 1`, both on by default): every GameUI window can be resized
  like the console, and each comes back where it was left after a restart
  (the console loads no `.res`, so build mode can't save its place). Walks
  the engine surface's popups through vgui2's own interfaces; only
  `Frame::SetSizeable`/`IsSizeable` are per-build addresses. See
  `src/window_layout.rs`.
- **DoD Studio window** (`ds_ui_panel`): our own window in the game, a
  GameUI `Frame` with a `PropertySheet` of tabs, like the Options window; its
  Playback buttons drive the demo player like the VCR bar's, and the tab
  borrows the bar's own time slider and label. By default
  (`ds_ui_viewdemo_in_panel 1`), `viewdemo` opens it on Playback and parks
  the bar off screen. A Console tab holds the real console's history and
  input line, and the console key opens it (`ds_ui_console_in_panel 1`,
  also on by default; `0` brings back the stock console). On a GameUI.dll
  build the window wasn't checked against it can't open, so the console key
  and `viewdemo` leave the stock console and VCR bar in use and say why once
  a session, with the DLL's timestamp and size
  (`src/studio_panel/unavailable.rs`). `GOLDSRC_HOOKS_DEBUG_PANEL_UNKNOWN_GAMEUI=1`
  is a diagnostic that makes the window treat a known build that way.
  A Highlights tab lists the playing demo's streaks, from Studio's analyzer
  cache or analysed in the game (`src/streaks.rs`, which links the `analysis`
  crate; a demo too big for the game's address space is refused, not tried).
  One `.res` per tab in `dod_addon\dodstudio_ui\` (`dod\dodstudio_ui\` without `-addons`), editable in
  build mode; never narrower than its tabs. See `src/studio_panel.rs`.
- **Loading progress on the VCR bar** (`ds_demo_show_load_progress 1`, on
  by default): while `viewdemo` is still reading a demo, the stock bar shows
  `n%` and a progress bar where its time label sits, then hides them. The
  controls come from the bar layout DoD Studio's launch writes to
  `dod_addon\resource\DemoPlayerDialog.res` (its own copy of the user's, with
  the two added), so a game started without `-addons` or without Studio shows
  nothing. See `src/demo_bar_progress.rs`.
- **Commands from Studio** (on by default): the game serves a local named
  pipe, `\\.\pipe\dodstudio-hl-<pid>`, and runs each line Studio writes
  to it as a console command on the next frame. Launch Preview uses it when
  the game is already open, sending `viewdemo` the demo and opening the
  Highlights tab instead of asking to relaunch. Remote clients are refused and
  only the game's own Windows user and SYSTEM may open it, to write
  (`src/pipe_security.rs`, #2161); `GOLDSRC_HOOKS_REMOTE=0` turns it off. See
  `src/remote.rs` and `native/src/sys/game_remote.rs`.
- **Events to Studio** (on by default): a second pipe,
  `\\.\pipe\dodstudio-hl-<pid>-events`, carries the capture pipeline's
  `[dod-studio]` markers from the game to Studio as the engine runs each
  `echo`, so a batch no longer depends on `qconsole.log` (issue #434, step 1).
  The DLL wraps the engine's `echo` command through its command list
  (`src/cmd_list.rs`, no per-build address). Markers queued before Studio
  connects are sent when it does. Only the game's own user and SYSTEM may
  open the pipe (#2161). `GOLDSRC_HOOKS_EVENTS=0` turns it off, and
  Studio then reads the log as before. See `src/events.rs` and
  `native/src/obs/pipe_tail.rs`.
- **Setting values to Studio** (on with the command pipe): a third pipe,
  `\\.\pipe\dodstudio-hl-<pid>-cvars`, answers each connection with every
  cvar and its value, read on the engine's thread at the next `HUD_Frame`
  from `cl_enginefunc_t` slot 101 (no per-build address; checked on both
  `hw.dll`s and build 7561's by `tools/verify_cmd_list_slots.py`). Under the
  fallback timer nothing is read and Studio is told the game is busy.
  Capture > Commands' Show Setting Values lists them (issue #478). Reading
  changes nothing in the game. A cvar whose name holds `password`, `passwd`,
  `rcon` or `secret` (`sv_logsecret`), or has `pw`, `pwd`, `pass`, `key` or
  `token` as one of its `_`-separated words, or that the game flags protected
  or privileged, is sent without its value.
  Only the game's own user and SYSTEM may open the pipe (`src/pipe_security.rs`).
  `GOLDSRC_HOOKS_REMOTE=0` turns it off too.
  See `src/cvar_list.rs` and `native/src/sys/game_cvars.rs`.
- **Batch end without Studio** (with the events pipe): if a batch's
  `BATCH_COMPLETE` goes by and no Studio is reading the events pipe five
  seconds later -- Studio was closed mid-batch -- the game runs `quit` itself
  instead of sitting there (issue #545). A connected Studio still ends the
  game as before. See `src/batch_end.rs`.
- **Reload the demo** (`ds_demo_reload`): plays the last `playdemo` or
  `viewdemo` again from the start, with the same name. The engine keeps no
  copy of the name, so the DLL wraps both engine commands to note it; the
  wrap goes through the SDK's command-list functions, with no per-build
  address. See `src/demo_reload.rs`.
- **`dem_forcehltv` takes effect now** (`ds_demo_forcehltv_now 1`, off by
  default): `dem_forcehltv 1` (or `0`) typed while a `viewdemo` demo plays
  loads that demo again as HLTV (or POV), held still through the load, and
  seeks back to the same time, pause and speed, in-eye on the recording
  player going to HLTV. The game reads the value only when a demo loads.
  Not during a review or a capture batch, not for an HLTV demo. See
  `src/forcehltv_now.rs`. Under `dem_forcehltv 1` the player who holds the
  viewer's slot no longer resets the spectator camera with every packet
  (`src/forcehltv_camera.rs`, on by default,
  `GOLDSRC_HOOKS_FORCEHLTV_CAMERA=0` turns it off).
- **Review highlights** (`ds_demo_review`, #623): plays each highlight
  DoD Studio queued at normal speed, pauses at its end for an answer, and
  sends each Yes/Maybe/No, kill range and note back to Studio on the
  events pipe. Pause and speed go through `DemoPlayer.dll`'s `SetPaused` and
  `SetTimeScale`, checked by `tools/verify_demo_seek_offsets.py`. See
  `src/review.rs`; a review of the demo the player has already read seeks
  in it instead of loading it again, matched by `GetFileName`
  (`src/demo_player_file.rs`, #1400), one still loading is waited for
  (#1578), and the Review tab's From the start /
  From here live in `src/review_ask.rs`. The answer comes from keys on the game screen (Y M N R B Space S,
  ESC for the Review tab), while a highlight plays (#1141) or at its end,
  through `client.dll`'s `HUD_Key_Event`, with a box
  drawn from `HUD_Redraw` saying which highlight plays, whose, from which
  demo file, its kill range (with the scan's in grey beside it when it was
  changed) and how long it lasts, and its whole note, labels and values in
  two colours (#660, #1399, #1437, #1601, `src/review_keys.rs`,
  `src/review_keys_draw.rs`, `src/review_header.rs`; which key says each
  letter on the player's keyboard, in `src/review_key_places.rs`, #1799; where the review is,
  demo and highlight and overall, in `src/review_progress.rs`, #1583); Up and
  Down step the speed through 0.25x to 4x while it plays
  (`src/review_speed.rs`), and PgDn and PgUp jump to the next or previous
  demo (#1601). The queue file Studio writes is read in
  `src/review_queue_file.rs`.
  `ds_ui_review_keys 0` pauses on the Review tab instead. A load past a
  minute says so on the box and the tab, and one still loading after three
  is stopped (`disconnect`) and ends the review (#1994), except at the
  engine's own load pace (`ds_demo_fast_load 0`, or a build the fast-load patch does
  not fit), which the slow line names and the review waits on; the `viewdemo` line
  and the load wait live in `src/review_load.rs`.
- **Refuses to join a server, except an HLTV proxy** (on by default):
  `connect` and `listen` first ask the address what it is (`A2S_INFO`, off
  the game thread, `src/server_query.rs`) and only join an HLTV proxy that
  says VAC is off; anything else is refused, with a console message and a log
  line, because joining a VAC-secured server with the DLL loaded is a ban
  risk. `connect local` (what `map` runs) still works.
  `GOLDSRC_HOOKS_ALLOW_CONNECT=1` turns it off, for testing on your own
  server. Wraps the engine commands the same way as the demo reload. See
  `src/connect_guard.rs` and `docs/vac_safety.md`.
- **Teammate name and health** (`ds_hud_hide_teammate_info 1`): hides the
  line under a POV demo's crosshair naming the teammate the player aims at.
  Writes `CHudBase::Draw` into the status bar element's vftable slot 3 -- one
  dword, no code patch. It replaced `ds_hud_hide_element <name>` (#342),
  whose other names went to the game's own cvars (`hud_saytext_internal 0`
  for chat, `cl_hud_objectives 0`, `cl_hud_objtimer 0`,
  `cl_hud_reinforcements 0`, `hud_deathnotice_time 0` for the kill feed) or
  to settings named after what they hide; see
  `docs/goldsrc_hud_elements.md`.
- **Objective icons** (`ds_hud_objectives`): places the territory-flag icon
  row in the top-left corner, and the objective timer beside it. The game draws
  both ~117 pixels lower at 1080p while spectating than it does in a POV demo,
  which is why the same map captured both ways does not line up -- see
  `docs/goldsrc_objective_icons.md`.

All of them live in one DLL since they share the same engine-interface
bootstrap. Each feature is driven by its `ds_*` cvar or command (see
[`docs/dodstudio_commands.md`](../docs/dodstudio_commands.md)); a few also have
a `GOLDSRC_HOOKS_*` environment variable that sets the startup state.

## Console lines

Every line the hook prints to the console on its own starts with
`[DoD Studio]`, so a player can tell it from the game's: a demo that stopped
or plays as a converted copy, a `connect` or a command it refused, a setting
it couldn't apply, a capture batch or review going on. A reply to a command
the player typed (a `ds_` command's output, its usage or help, a status, a
setting's new value, a button or key in the DoD Studio window) carries no
tag, since whoever typed it knows who answers. A refusal by the review lock
is the review's notice, whatever command it refuses (a stock one or a `ds_`
one such as `ds_demo_seek_to`), so it is tagged: the review speaks there,
not the command. Notices go through
`commands::console_notice`, which adds the tag once, and replies through
`commands::console_print`; `source-checks/tests/console_notices.rs` fails CI
on a raw print in a file whose every line is a notice. The batch markers
Studio reads (`[dod-studio] ...`, `native/src/obs/log_tail.rs`) are not
notices and keep their own lower-case tag.

## Engine builds

The hook runs on the pre-Anniversary (2020) and 25th Anniversary engines, and,
best effort, on the older pre-Anniversary 2017 build (Half-Life build 7561),
which some movie installs still use: what isn't mapped for it refuses. It is
the 2020 code at other addresses (its `client.dll` is byte-identical): the
modules keyed on a DLL's identity (`studio_panel`, `vcr_sync`,
`engine_buttons`, `demo_list_folders`, `demo_other_drives`, `window_layout`,
`map_light`, `demo_seek`) and a few pinned engine signatures (`engine_center_print`,
`plugin_text`, `lightmap_rebuild`, `lightmap_gamma`, the damaged-demo centre
print, `anim_fix`'s `demo_weapon_anim`, `gun_fov`) carry an entry for it, and the rest find it by their pre-Anniversary
signatures. No install here has it, so its entries are checked against a
tester's DLLs: the verify scripts take `--build-7561 <folder>` (or
`DODSTUDIO_BUILD_7561`) and otherwise say they skipped it
(`tools/build_7561.py`). `docs/features.md` §10 lists what differs there.

## Threads and locks

Almost everything here runs on the engine's thread: `commands::poll` from
`HUD_Frame`, the render and engine detours, console commands and user-message
handlers. A lock only that thread takes never waits, so most of the crate's
`Mutex`es are fine on the frame path (#1808 audited all of them). Other threads
are few, and each does its slow part (a file, a pipe, a UDP query, a demo read)
before it takes a lock, then holds it for one store:

- **Workers that hand a result back:** the look-ahead read (`lookahead`), the
  spray lambda read (`spray_lambda`), the HLTV spray builder (`spray_hltv`),
  the streaks analysis (`streaks`), the review ask (`review_ask`), the
  protocol-47 ask (`old_protocol`), the connect check (`connect_guard`), folder
  counts (`folder_counts`) and the demo span read (`studio_panel/hook/load_progress`).
  Where the engine thread reads one every frame it uses `try_lock`/`try_read`
  and skips that frame when the worker holds it, except `spray_hltv`'s table,
  which only the engine thread writes, so its blocking read never waits (a
  second writer would break that). The engine thread's blocking takes are on events (a command, a demo picked, a folder listed, a table
  change), where the wait is at most the worker's one store.
- **Threads that share no lock with the frame path:** the pipe servers
  (`remote`, `events`, `cvar_list`: channels and atomics; `cvar_list`'s
  watcher only cancels its server's blocked write), the hang watchdog, the frame-times writer,
  the rosters fill, the damaged-demo walk and tell, the crash dump writer
  (`crash_dump`: events and atomics; the faulting thread only stores and
  waits), the DllMain worker
  (`lib.rs`), the protocol-47 answer reader (`old_protocol`), and
  `debug::report`, which any thread may call (one append, no lock).
- **`patch::WRITE_LOCK`** is shared on purpose with the HLAE window watch
  (`hlae_window`) and the module watch of a game on another desktop
  (`other_desktop`): every code write goes through it (CLAUDE.md, "One thread
  patches the game").
- **The fallback timer** (`engine/frame.rs`) runs the per-frame callbacks only
  when the `HUD_Frame` hook never landed; it then shares the engine thread's
  locks, a degraded start the log names.

A new thread follows the same pattern: do the slow work outside the lock, hand
the result over with one store (or a channel), and read it from the frame path
with `try_lock`/`try_read`, never a blocking `lock`. Start it with
`crate::threads::spawn` (a `std::thread::Builder::spawn`, never
`std::thread::spawn` or `std::thread::scope`, which panic and end the game when
Windows can't make the thread), log the error and undo what was set up for it
(`source-checks/tests/hook_threads.rs`, #2168).

## Building

DoD 1.3 (and the whole GoldSrc engine) is **32-bit**, so this must be built
for the `i686-pc-windows-msvc` target, not the default 64-bit one:

```
rustup target add i686-pc-windows-msvc   # one-time
cargo build -p goldsrc-hooks --release --target i686-pc-windows-msvc --lib
```

Produces `target/i686-pc-windows-msvc/release/dodstudio_goldsrc_hooks.dll`.
The crate has no binaries: it ships without an injector (#784), because a DLL
loaded into a running game is too late to do anything (see below).

`build.rs` bakes a build id into the DLL (`src/build_id.rs`): the version and
git commit, plus `dirty` and the UTC build time when the crates it is built
from have uncommitted changes. The hook logs it at start (`goldsrc-hooks
build ...`), and Studio reads it from the file and from a running game's copy
to tell two builds at one path apart before reusing the game (#1143). The DLL
also carries `cvar_defaults.tsv` as text (`src/cvar_defaults.rs`), which Studio
looks for the same two ways before it shows a `ds_` setting's default (#1980).

## Testing manually

> [!WARNING]
> **Never join a server from a game you loaded this DLL into, and never load
> it into a game you are about to play online with.** This DLL patches the
> game in memory, which is what VAC detects. Only use a movie copy of
> the `dod` folder (or of Half-Life). The DLL refuses `connect` once it has hooked the engine, but
> don't rely on that alone. See [`docs/vac_safety.md`](../docs/vac_safety.md).

The DLL has to be in the game **before `client.dll` starts**: it reaches the
engine only through `client.dll`'s `Initialize` (`src/engine/client_exports.rs`). Without
DoD Studio, start the game through HLAE's command-line launcher, the way
Studio and `tools/game_probe.py` do:

1. Set any `GOLDSRC_HOOKS_*` environment variables you want in the shell you
   launch from, plus `SteamAppId=30` (without it Steam refuses the game).
2. From HLAE's own folder (HLAE needs it as the working directory), with
   Steam running, run this as one line:

   ```
   HLAE.exe -customLoader -noGui -autoStart
     -hookDllPath <HLAE folder>\AfxHookGoldSrc.dll
     -hookDllPath <path>\dodstudio_goldsrc_hooks.dll
     -programPath "<movie install>\hl.exe"
     -cmdLine "-game dod -insecure -windowed -condebug -addons"
   ```

   `-addons` lets the game read the DoD Studio menu entry the DLL writes into
   `dod_addon`.

   Adding `-ds_crash_test` to `-cmdLine` crashes the game on purpose about
   300 frames after it reaches the main menu (`src/crash_test.rs`), to check
   the crash recorder's `CRASH:` block and its dump on an install. Studio
   never adds it.
3. Check `%APPDATA%\dod-studio\logs\dodstudio_goldsrc_hooks_<YYYYMMDD>.log`
   for its own diagnostics (it never pops a dialog: it is meant to run inside
   an unattended capture pipeline). `ds_debug_status` in the console lists
   what installed.

   In that path, `%APPDATA%\dod-studio` stands for the hook's data folder:
   the one Studio passes in `DOD_STUDIO_DATA_DIR` on every launch (its own
   app data folder, so a test Studio's game uses the test folder), and
   `%APPDATA%\dod-studio` itself only when nothing is passed.
   The hook keeps every file it shares with Studio there (window layout,
   Demos tab state, players table, analyzer cache, frame times) and names it
   near the top of each session's log (`data folder: ...`;
   `src/data_folder.rs`, #1923). `DOD_STUDIO_LOG_DIR` still moves the log
   alone. Each Studio keeps its own analyzer cache: a game whose Studio has
   closed, or one started without Studio (`game_probe.py`), asks whichever
   Studio is open, and when that Studio's result lands in another folder the
   game analyses the demo itself.

**Loading the DLL into a game that is already running does not work**, which
is why no injector ships with it (#784). The DLL loads and its worker thread
starts, but `client.dll`'s `Initialize` has already run, so after 30 s the log
says `timed out waiting for client.dll's Initialize to run; fixes not
installed this session`. Nothing is registered: no `ds_*` commands or cvars
(typing one does nothing, and `ds_` autocompletes nothing), no command or
events pipe, and **no connect refusal**. A demo then plays as in the stock
game. Checked on both builds (#784). The DLL has to load before `hl.exe` runs
its first instruction (a suspended start), which is what HLAE's
`-customLoader` does.

## Scripted in-game tests

`tools/game_probe.py` runs one in-game test end to end and writes a report:
it launches the game the way Studio does (HLAE plus this DLL, windowed,
`-condebug`), plays a demo, then runs steps -- console commands over the
remote pipe, waits, `waitfor`/`expect` checks against the console and hook
logs, and screenshots (a frame recorded by HLAE, so the game can stay behind
other windows). It always ends the game it started. Reports and screenshots
go to `game-probe/<timestamp>/` under the folder named by the `DS_TEST_OUT` environment variable (default: `dodstudio-tests` in the system temp folder), or to `--out`.
The game gets `dod-studio\` in that run folder as the hook's data folder (`DOD_STUDIO_DATA_DIR`), so its log, players table, analyzer cache and window layout stay out of the user's own `%APPDATA%\dod-studio`, and it reads no Studio settings from there; `--owner-data`, or `DOD_STUDIO_DATA_DIR` already set to a full path, keeps the folder that would be used without the probe (#2038).

It refuses to run unless Steam is signed into the one account in-game tests
may use -- named in a local file outside the repo,
`%APPDATA%\dod-studio\game_probe.json`, and checked in the registry right
before launch; no file, no test -- no `hl.exe` is
already running, and the install is one of the two movie installs. See the
script's docstring for the steps and flags; `--check` runs only the refusal
checks. `--at-launch` starts the demo from the launch command line
(`+playdemo`) instead of over the pipe once the game is up, as a demo named
at launch loads, which matters for first-demo bugs (#546). Each `grab` closes the console window first
(`hideconsole`) so a stray key can't cover the screenshot; `grab <name> keep`
or `--keep-console` grabs it as it is (#894).

## Status

Per-feature details, and what is live-proven versus established by static
analysis only, are in each module's `//!` doc and the linked `docs/` pages
(listed under "The hook DLL" in the [docs index](../docs/README.md)).
`tools/` holds a verifier per patched site, which checks the Rust constants
against a real `client.dll` or `hw.dll`. `tools/name_client_dll.py` names
`client.dll`'s functions from the symbols in DoD's Linux `client.so`; start
new client-side work from its map
([goldsrc_linux_debug_symbols.md](../docs/goldsrc_linux_debug_symbols.md)).

`src/texture_hires.rs` swaps in upscaled map textures, model skins, sprites
(world sprites and the HUD's atlases -- kill feed, weapon icons, scopes, but
not the crosshairs, which stay stock -- the latter uploaded with mipmaps so they stay clean at the HUD's
1:1 draw, #728), decals, detail textures and skies as the game loads them: on when there's a
`dodstudio_hd` folder (`dod_addon`, or `dod` from before #415), `ds_hd_enabled 0/1` in game, and
`GOLDSRC_HOOKS_TEXTURE_HIRES=0/1` to force it at startup. `tools/hd/` holds
the scripts that build
those files; see its [README](tools/hd/README.md). It works the same on the 25th Anniversary
`hw.dll` (#370), from that build's own offsets
(`tools/verify_texture_hires_offsets.py --anniversary`).

`src/spray.rs` does the same for player sprays (#428): in a demo, while
`ds_player_overrides` is 1, a player's spray becomes what Studio's
Players table (Configuration > Players, mirrored to
`%APPDATA%\dod-studio\goldsrc_hooks_players.txt`, read by
`src/player_table.rs`) gives that player. `src/spray_hltv.rs` shoots every
spray from a PNG (and every "no spray") as a spray of its own, built at the
tab's spray size, in place of the engine's -- whether or not the demo saved
one, POV or HLTV (#368) -- through the engine's own custom-spray path, on
both builds (`tools/verify_hltv_spray_offsets.py`, `--anniversary`); with HD
textures on, its upload gets the PNG itself. A spray the demo saved is drawn
untouched ("From the demo"). `src/spray_lambda.rs` does the same for the
stock lambda a server places when it has no custom spray for a player: the
recorder's in a POV demo gets their table spray, any other the fallback
(#1322; `tools/verify_lambda_spray_offsets.py`, `--anniversary`).
`ds_player_spray <name>` makes a `logos\<name>.png` the user's own spray for
live play by writing the game's `tempdecal.wad` (with a backup).
`src/player_crosshair.rs` gives the crosshair on screen (the recorder's in
POV, the in-eye target's in HLTV) the table's sprite and tile, through the
`SPR_Set`/`SPR_Draw*` hooks `src/hud_sprites.rs` already has in client.dll's
`gEngfuncs` copy: no code patch, one table for every install.

`src/demo_console_keys.rs` stops Alt (so Alt+Tab), Tab and every printable
key opening the console in a POV demo, which the engine's `Key_Event` does
there but not in an HLTV demo (#894): one byte, both builds
(`tools/verify_demo_console_keys_offsets.py`). The console key still opens it.
On by default; `GOLDSRC_HOOKS_DEMO_CONSOLE_KEYS=0` turns it off.

`src/demo_damage.rs` notices a `playdemo` (or `timedemo`) that stops on a
damaged frame, or at the engine's entity limit (256 on the pre-Anniversary
build), or a POV demo loaded with `dem_forcehltv 1` that stops in the message
parser (a line, tagged `[DoD Studio]`, that says where it stopped early and
that the game couldn't read the recording past that point, with no Repair
toast, #2297; who made the demo is read from the file on the first frame after
a forced load; since `src/demo_old_updates.rs` plays the #2297 demo through,
the line is for a connection stall with that fix off or not installed
(`GOLDSRC_HOOKS_DEMO_OLD_UPDATES=0`, or a `Core.dll` it doesn't know), or a
file whose content is bad), and says
so in the console, the hook log and a `DEMO_DAMAGED` / `DEMO_ENTITY_LIMIT` /
`DEMO_FORCED_HLTV` event to Studio (#1373): one entry detour on each of
`Host_EndGame` and `Host_Error`, both builds
(`tools/verify_demo_damage_offsets.py`). Under `viewdemo`, which reaches
neither, `src/demo_damage/viewdemo.rs` holds what the demo player loaded
against a walk of the file's frames once the load ends. A damaged demo also
gets a line on the DoD Studio window's loading strip, a centre print while
nothing is being captured (`pfnCenterPrint`, checked per build by
`tools/verify_center_print_offsets.py`), and a `damaged` request over Studio's
game pipe, which shows a toast with Repair (`src/demo_damage/tell.rs`). It
only reads. On by default; `GOLDSRC_HOOKS_DEMO_DAMAGE=0` turns it off.

`src/old_protocol.rs` plays DoD Studio's converted copy of a 2004-era
protocol-47 demo started with `viewdemo` (the in-game Load Demo window, the
Demos tab, the console), which the demo player's `Core.dll` refuses (#1549,
`docs/goldsrc_protocol_47.md`). `demo_reload`'s `viewdemo` wrapper hands it
each named `viewdemo` first: it reads the first 16 bytes of the file the name
opens, and for a protocol-47 demo runs no `viewdemo`, asks Studio over its game
pipe for the copy (`convert <path>`) on a thread of its own, and plays the copy
on a later frame. Without Studio, or when the copy can't be made, the console
says why and a centre print points there. No engine code is patched.

### Picture fixes, off by default (#1822)

Each changes what a demo looks like, so each has its own cvar, `0` by default
(docs/hook_setting_rules.md, "Stock look by default"). The environment variable beside it takes
the fix out of the session for a diagnosis, whatever the cvar says.
`docs/dodstudio_commands.md` has each in full.

| Module | cvar | What `1` does | Session off switch |
| --- | --- | --- | --- |
| `src/spectator_hud.rs` | `ds_spec_hud_below_bar` | While spectating, the objectives, their timer, the kill feed and the minimap sit below the spectator bar instead of under it. | none |
| `src/pov_map_keys.rs` | `ds_hud_ignore_pov_map_keys` | `+map` and `+mapzoom` do nothing while a POV demo plays (#1441): the recorder's presses would cycle the viewer's `_cl_minimap`, and the map never draws in POV playback (#897), so all that shows is the full map's side effects, no crosshair and no flag row, for the rest of the session. Wrapped through the command list, no code patch. | `GOLDSRC_HOOKS_POV_MAP_KEYS=0` |
| `src/weapon_list.rs` | `ds_hud_hide_weapon_list` | With `hud_fastswitch 1`, no weapon list while a demo plays (#1032). | none |

### Fault fixes, on by default (#1933, #1958, #2042)

Each changes the picture, but fixes a fault nobody would choose rather than a
look, so its cvar is `1` by default (docs/hook_setting_rules.md, "Stock look by default"). A
saved `0` (the Settings tab's `settings.cfg`, or a config) still turns it off.

| Module | cvar | What `1` does | Session off switch |
| --- | --- | --- | --- |
| `src/lightmap_gamma.rs` | `ds_map_fix_dark_first_load` | PRE: the session's first demo has the lighting every later demo has (#365). Read as a map loads. | `GOLDSRC_HOOKS_LIGHTMAP_GAMMA=0` |
| `src/spectator_stuck_pitch.rs` | `ds_spec_fix_stuck_pitch` | An HLTV demo's first-person view no longer stays level after a POV demo that ended with its recorder dead (#1958). No code patch; `tools/verify_stuck_pitch_offsets.py`. | none |
| `src/sprite_blend.rs` | `ds_view_fix_dark_sprites` | No dark, dotted crosshair and sprites after `gl_spriteblend 0` at the first sprite load (#467). Both builds; reaches sprites loaded after it is set, so it is read at start-up from `settings.cfg`. | `GOLDSRC_HOOKS_SPRITEBLEND_FIX=0` |
| `src/strafe_twitch.rs` | `ds_player_fix_model_flicker` | An HLTV demo's strafing players' models no longer flicker round for a frame (#927). | none |
| `src/spectator_chase_pvs.rs` | `ds_spec_fix_chase_culling` | An HLTV demo's chase cameras draw the players and models the engine culled from the map's origin (#918). | `GOLDSRC_HOOKS_CHASE_PVS=0` |
| `src/env_models.rs` | `ds_map_fix_forcehltv_models` | A POV demo played as HLTV draws the map's own models. | `GOLDSRC_HOOKS_ENV_MODELS=0` |
| `src/map_old_build.rs` | `ds_map_fix_old_build` | A demo recorded on an older build of its map draws each piece it spawned, and hides what today's map no longer has (#1540). | none |
| `src/lightmap_rebuild.rs` | `ds_map_relight_on_gamma` | PRE: a gamma change relights the map (#662). | `GOLDSRC_HOOKS_LIGHTMAP_REBUILD=0` |
| `src/anim_fix/recorded_resets.rs` | `ds_spec_skip_recorded_gun_resets` | With `ds_spec_match_pov` driving the view, the gun resets a spectator's recording holds are dropped (#1768). Read only then, so match POV switches it; `0` is for a diagnosis. | none |

### A game on another desktop

A game can be started on a Windows desktop of its own (`CreateDesktop`, for a
test nobody should see). The mouse is shared all the same, so such a game would
lock the user's pointer into its window's area and could change Windows' mouse
acceleration. `src/other_desktop.rs` finds out as the DLL starts, and
`src/behind_imports.rs` then swallows the game's calls on the pointer. On the ordinary desktop nothing is hooked for it.
No setting. The hook log names the desktop and every module it holds back.

### Always-on crash and load guards

Each is on by default, because it only acts where the game would otherwise
crash, load nothing or get slower. Set the variable to `0` to turn it off, where the row
names one.

| Module | Stops | Off switch |
| --- | --- | --- |
| `src/tempent_fix.rs` | `client.dll+0x225cc` crash: DoD writes into a temporary effect entity the engine never gave it (#374). `ds_debug_status` shows how many effects it skipped. | `GOLDSRC_HOOKS_TEMPENT_FIX=0` |
| `src/hull_trace_guard.rs` | `hw.dll+0x6c839` stack-overflow crash from a previous map's collision data after `playdemo` (#384), and a freeze in the same function when a particle is made without a position (#2407, seen on the 25th Anniversary build). Both engine builds. | `GOLDSRC_HOOKS_HULL_TRACE_GUARD=0` |
| `src/hud_sprite_guard.rs` | `hw.dll+0x11938` crash (25th Anniversary `+0x19d0d1`), reading `0x184`: a demo loading while the recorder carries an objective item (the TNT), whose icon the HUD still draws after the engine unloaded its sprite (#2480). The game's own bug, on both builds. `ds_debug_status` shows how many it skipped. | `GOLDSRC_HOOKS_HUD_SPRITE_GUARD=0` |
| `src/hltv_print_fix.rs` | `ucrtbase.dll` crash reading a small address at a `viewdemo` load with `developer` on (25th Anniversary): the engine prints a demo's `TextMsg` text as a format string, so a `%s` in it reads the stack (#1851). Every engine build patched, 7561 included (`tools/verify_hltv_print_offsets.py`). With `developer` on, such text prints as recorded; the pre-Anniversary build used to print stack data in its place (#1927). `crash_report.py` names the crash. | `GOLDSRC_HOOKS_HLTV_PRINT_FIX=0` |
| `src/demoplayer_dict_cache.rs` | `DemoPlayer.dll+0x48e0` crash on a second `viewdemo` of an HLTV demo in one session (25th Anniversary): the demo player's event dictionary grows and keeps a lookup cache that points into the freed array (part of #1392). Both builds patched (`tools/verify_demoplayer_dict_cache_offsets.py`). `ds_debug_status` shows how often it cleared the cache. | `GOLDSRC_HOOKS_DEMOPLAYER_CACHE_FIX=0` |
| `src/demo_directory_reset.rs` | A demo cut off before its end loading nothing (`ReadDemoPacket: message length > MAX_POSSIBLE_MSG`) when `viewdemo` plays it after another demo in the session: `Core.dll` reads the missing directory's entry count into a field that still holds the last demo's, so it starts at an offset that isn't a frame (#1983). Also one with two section marks (`NextSection` frames) in a row after its loading part ending right there, first or not: without a directory `Core.dll` counts to two of them, and now to 1,024 (#2273); for that the hook loads `Core.dll` just before the first `viewdemo` does. Not a crash: the game loads nothing, or only the loading part. Every engine build patched, 7561 included: its `Core.dll` matches the pre-Anniversary signature (`tools/verify_demo_directory_reset_offsets.py`). | `GOLDSRC_HOOKS_DEMO_DIRECTORY_RESET=0` |
| `src/demo_old_updates.rs` | `viewdemo` stopping with "Server disconnected" (`svc_bad` under `dem_forcehltv 1`) where the recorder's connection stalled for 64 packets or more (0.64 s at 100 a second): the server built its updates on newer packets than the ones they name, and `Core.dll` believed the names (part of #2297, `analysis::server_frames`). Where the packet a server really used was lost, an update can still be short of entities; its count is lowered to what it holds, so the demo plays on. Both builds patched (`tools/verify_demo_old_updates_offsets.py`); 7561 only when its layout matches. HLTV demos are left alone. | `GOLDSRC_HOOKS_DEMO_OLD_UPDATES=0` |
| `src/map_file_leak.rs` | `Fatal Error: COM_LoadFile: not enough space for maps/<map>.bsp`, or a silent exit, after about 30 map loads on the pre-Anniversary build: DoD's client leaks a copy of every map's `.bsp` (#1232). `ds_debug_status` shows how many it freed. | `GOLDSRC_HOOKS_MAP_FILE_LEAK_FIX=0` |
| `src/pmove_guard.rs` | `hw.dll+0x3a77c` crash when the session's first demo sends `InitHUD` before the engine's `pmove` pointer is set (#546). | `GOLDSRC_HOOKS_PMOVE_GUARD=0` |
| `src/restart_guard.rs` | A change of video mode (Options > Video) crashing the 25th Anniversary game (#2353), or leaving the pre-Anniversary one without DoD Studio and HLAE (#2354): the engine restarts itself inside the same `hl.exe`. Its `_restart` command does nothing, and a line in the console, which is brought up to show it, says where the size is set (Studio's Configuration > Output Format) and to start the game again for anything else. | none |
| `src/map_model_guard.rs` | `client.dll+0x4a3f0` crash as a demo's map appears: DoD draws the map's own models from the player's copy of the map, and reads the header of one that isn't loaded, as when the demo never names it (#1495). That model is left out. The hook log and `ds_debug_status` name it. | `GOLDSRC_HOOKS_MAP_MODEL_GUARD=0` |
| `src/map_name_guard.rs` | `client.dll+0x888a9` crash when a demo ends by itself, seen in capture batches: the spectator panel asks for the map's name with no map loaded, and the client's `COM_FileBase` can write past the stack on an empty one (#1965). The panel gets an empty name instead and the batch goes on with the next demo; no code is patched (`tools/verify_map_name_guard.py`). `ds_debug_status` shows how many it answered. | `GOLDSRC_HOOKS_MAP_NAME_GUARD=0` |
| `src/env_models/forgotten.rs` | The game getting slower with each jump back: when `InitHUD` comes again on the same level, DoD leaves the hidden entity that draws the map's own models on the engine's list and makes another, and each one draws them all (#2481). Every one but the client's own is ended, whatever `ds_map_fix_forcehltv_models` says. `ds_debug_status` shows how many. | `GOLDSRC_HOOKS_ENV_MODELS=0`, which turns the map models fix off too |
| `src/spec_mode_guard.rs` | The same crash from a typed `spec_mode` with no map loaded (#1965). The command does nothing then and says why in the console and the hook log. | none |

A crash inside the game leaves no dump, WER record or event-log entry, because
GoldSrc installs its own unhandled-exception filter. `src/crash.rs` logs the
faulting address as `module+RVA` so a crash is diagnosable from the log alone. A crash nothing handles also gets a minidump, `crash_<date>_<time>_<pid>.dmp` in `%APPDATA%\dod-studio\logs\dumps\` (one per session, the newest 5 kept): `src/crash_dump.rs` puts an unhandled-exception filter in front of GoldSrc's, so a fault the engine handles never gets one. The pre-Anniversary engine's own handler takes a crash on its thread before that filter, so a fatal-looking fault on the engine's thread is dumped where it is first seen, and the dump is deleted (with a `CRASH:` line saying so) if the game then draws another frame, at most 3 times a session; and its own thread writes the dump while the faulting thread waits, named on a `CRASH:   dump` line that ends with the fault the dump is of (the `CRASH:` block above it may be an earlier fault's, since that block is written only for the first 8 fatal-looking faults). Crash and freeze dumps are small (stacks, modules, the memory the stacks point into and the memory-region list, a few MB, with no environment or command line), enough for a stack trace and well under the 40 MB Sentry takes. With the `DOD_STUDIO_DETAILED_DUMPS` environment variable set to `1` (`setx`, then restart Studio, which hands the game its environment) they also hold the modules' data sections and the process blocks (about 42 MB), for the developer's own PC. Each distinct breakpoint (`int3`, `0x80000003`) address also gets one `BREAKPOINT:` line, up to 8: usually harmless, but if the game exits with that code, the last one says where. A panic in this DLL ends the game through `panic = "abort"`, which skips that handler, so `src/panic_log.rs` writes a `PANIC:` line (message, source file and line, thread) first. A freeze leaves only Windows' "not responding", so `src/hang.rs` watches for the engine thread drawing no frame for 20 s (`ds_debug_hang_report_seconds`, `0` off) and then logs where it is stuck as a `HANG:` block (`module+offset` frames), writes a minidump to `%APPDATA%\dod-studio\logs\dumps\`, and logs `HANG-END:` if frames come back; during a capture batch it also tells Studio, `GAME_FROZEN` / `GAME_RESUMED`, which warns on the Capture page (#2388); a stall where the engine is still loading textures (a first map with HD textures) gets a `SLOW-LOAD:` line instead, with no dump, until no texture has arrived for the threshold or the stall has lasted 6 thresholds. It only reads and never ends the game. `tools/crash_report.py` summarises every crash and freeze on record: grouped by where it happened (a crash inside one of Windows' own modules, the C runtime's included, by the module and its known issue when it has one, else by its first frame outside them, since Windows' offsets move with its updates and the stack is a scan that can hold data words, #1997), with what led up to it, which map was loaded, the engine's own fatal errors from `qconsole.log`, and which crashes are already known.
