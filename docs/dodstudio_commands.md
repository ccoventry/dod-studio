# The `ds_*` console surface

One place to scan the whole `goldsrc-hooks` cvar/command surface without
grepping `commands.rs`. Closes issue #313.

Every name here shares the `ds_` prefix ([`names.rs`](../goldsrc-hooks/src/names.rs)'s
`console_name!` macro). `ds_debug_status` reports the live value of
everything below in one place (cvars unconditionally; the two fixes with
preconditions only while enabled), and each item's own doc file has the full
engine-level detail this table deliberately doesn't repeat.

Diagnostics (status, logging, the HD miss list) all sit under
`ds_debug_`, so typing that prefix in the console lists every one of
them; everything else is a setting you'd use for a capture. No name is the
start of another, because the console's autocomplete would otherwise swap
the shorter one for the longer when you press space.

**Scope:** the surface actually on `dev` today. Entries still in open PRs are not listed -- update this file as
part of merging each one, the same way every one of them already updates
`README.md`'s own control-surface list.

## Cvars

A cvar shows up in the console's own type-ahead with its current value,
answers a bare-name query, and can be set from `+name value` on the launch
line or a line in any `.cfg` the user execs -- unlike a command, none of that
needs remembering a subcommand shape. None of them are `FCVAR_ARCHIVE`: the
game never writes one into the user's `config.cfg`, matching the pipeline's
standing "user `.cfg` files are never written" rule (`CLAUDE.md`).

A setting changes nothing about what a demo looks or sounds like by default
(#1740, #1822): anything that changes the picture or the sound defaults to
`0` and has its own cvar, bug fix or not, however much of an improvement it
seems (hiding part of the HUD, the death cam, the pixel-perfect crosshair).
Only crash, stability and function fixes that change neither default on, and
so may a setting of Studio's own that changes neither (a resizable window,
how fast a demo loads, the Load Demo list) and a setting that acts only on
files the user installed (HD textures, map cfgs and lighting). Some fixes change
the picture and still default to `1`, because each fixes a fault nobody would
choose, not a look: `ds_map_fix_dark_first_load` (#1933),
`ds_spec_fix_stuck_pitch` (#1958), and, since #2042,
`ds_view_fix_dark_sprites`, `ds_player_fix_model_flicker`,
`ds_spec_fix_chase_culling`, `ds_map_fix_forcehltv_models`,
`ds_map_fix_old_build` and `ds_map_relight_on_gamma`. Each keeps its cvar, and a
`0` in a config still turns it off. `ds_spec_skip_recorded_gun_resets` is `1` too and
is read only while `ds_spec_match_pov` drives the view, so Match POV switches
it (#2042). The rule and its
reasons are in `docs/hook_setting_rules.md`, "Stock look by default". Match POV, the sniper
scope, the MG reload prompt and `ds_hud_hints_follow_ah` default to `0` for
this reason (#1770, #1819), and so does
every other fix to a demo's picture or sound (#1822): the restored gunshots
(which add sound and effects the demo itself does not hold), and three of the
eight that were on with no cvar until #1822 gave each one
(`ds_spec_hud_below_bar`, `ds_hud_ignore_pov_map_keys`,
`ds_hud_hide_weapon_list`). Where any of these fixes has an environment switch
(`GOLDSRC_HOOKS_...=0`), the switch still takes the fix out of the session
for a diagnosis, whatever the cvar says; the cvar is the player's switch.

| cvar | default | what it does | doc |
| --- | --- | --- | --- |
| `ds_spec_match_pov` | `0` (off) unless `GOLDSRC_HOOKS_SPEC_MATCH_POV=1` at launch | one switch for making a spectated first-person view look like the player's own recording. It turns on six things together: the first-person weapon's animations (firing, reloading, drawing, the bipod families, and grenades including primed ones); the spectator crosshair drawn as the POV view draws it: the `sprites/customXHair.spr` tile `cl_xhair_style` gives it, or for `cl_xhair_style 0` the red crosshair with its gap following the watched player's weapon, bipod or sandbag and speed (#308; a Players-table crosshair for that player wins; loses to `ds_hud_hide_crosshair`), and hidden when the player's own would be while playing: sprinting, in the air after a jump, going prone or getting up, crawling, on a ladder, reloading, just after a weapon switch, cycling a bolt rifle, holding a knife, spade or sniper rifle, or a machine gun that is not deployed (a zoomed sniper shows no crosshair even without this, as the game's spectator crosshair skips a zoomed view, so with `ds_hud_show_scope 0` the middle of their zoomed view is empty, as it is in the stock HLTV view; the scope needs `ds_hud_show_scope 1`); the camera dropping to the ground when the player goes prone, where the game leaves it at crouch height; the camera looking where the player looks while they crawl prone, where the game levels it because the server sends a crawling player's pitch as 0 (#1892; where their pitch ends up comes from the demo file read ahead of playback, #1154); the camera going down into a crouch over the 0.4 s their own view takes and ending when theirs does, where the game drops it four times faster and later, and back up at their own view's speed (#1144; to start with their view it reads the demo file ahead of playback on a background thread, #1154, and `ds_debug_status` says what it read); and the gun lowering off screen while they sprint, jump, go prone, crawl or climb a ladder, as their own does, and coming back up as theirs does when they let go of sprint running off an edge (#704, #1154) (`goldsrc-hooks/src/spectator_gun.rs`). All six stand down while a POV demo plays, which is the recording they match (#613); live play and HLTV demos are unaffected. The gunshots a demo lost are not part of it any more: they are `ds_sound_restore_gunshots`, in HLTV and POV demos alike (#1036). So a config that sets `ds_spec_match_pov 0` to silence the restored gunshots now needs `ds_sound_restore_gunshots 0` as well, and the "log every restored gunshot" that `ds_spec_match_pov 2` used to turn on is `ds_sound_restore_gunshots 2`. Off by default, so an HLTV demo's first-person view is the game's own (#1770); `ds_spec_match_pov 1` or the built-in Clean clips profile turns it on. It replaces `dodstudio_hltv_show_viewmodel_animations`, `dodstudio_hltv_play_missing_gunshots` and `dodstudio_match_pov_crosshair`; `dodstudio_hltv_gunshots_fix` and `dodstudio_hltv_gunshot_attenuation` are gone, since making gunfire carry further than POV hears it is not matching POV | [`goldsrc_hltv_animation_fix.md`](goldsrc_hltv_animation_fix.md), [`goldsrc_hltv_missing_gunshots.md`](goldsrc_hltv_missing_gunshots.md), [`goldsrc_crosshair.md`](goldsrc_crosshair.md) §2, [`goldsrc_spectator_camera.md`](goldsrc_spectator_camera.md) |
| `ds_spec_skip_recorded_gun_resets` | `1` | drops the resets of the first-person gun to idle that a demo recorded by a spectator's client on an HLTV proxy holds, while `ds_spec_match_pov` drives the spectated view. That client recorded its own reset at every weapon switch of the player it watched, and played back each one snaps the gun on screen to idle: on that player, in the middle of the draw the fix has just started; on anyone else, in the middle of a draw, shot or reload of a switch that never happened (#1746, #1768). The live client puts the gun on idle itself, with the right sleeves, when the player on screen switches. Does nothing with `ds_spec_match_pov 0`, in a POV demo (those frames are the recorder's real animations), or in a proxy's own recording (it holds none). In a POV demo forced to HLTV (`dem_forcehltv 1`) the frames are the recorder's real animations too: they pass while the first-person view is on them and the resets are dropped while it is on anyone else; the hook reads which demo it is and who recorded it from the file, and until it has (or if it can't), the resets are dropped as in any spectated demo, forced or not (no forced POV demo was seen to replay any, #1755). Each play of a demo logs one line saying what the rule decided and why, and again when that changes; `ds_debug_status` counts the drops and shows what the rule sees (the file's answer, the load's `dem_forcehltv`, the first-person target). On whenever `ds_spec_match_pov` drives the view (#2042): `1` by default and read only then, so Match POV switches it; `0` only brings the recorded resets back, to tell a gun problem from this rule | [`goldsrc_hltv_animation_fix.md`](goldsrc_hltv_animation_fix.md) §9 |
| `ds_debug_log_weapon_model` | `0` | logs the third-person weapon model the spectated player holds, each time it changes; every change of the sequence the first-person gun is on, whoever made it; and, in a view `ds_spec_match_pov` drives, each weapon animation the demo itself replays and whether `ds_spec_skip_recorded_gun_resets` dropped it (#1746; the first 100 drops and 100 passes of each play of a demo, then one line saying the rest go unlogged); and, while a prone player crawls in a view `ds_spec_match_pov` drives, the crawl pitch's start-overs, lines and, per snapshot, the camera pitch the engine drew and the one put in its place (#1892; the first 100 snapshots of each crawl, at up to 100 a second) | [`goldsrc_hltv_animation_fix.md`](goldsrc_hltv_animation_fix.md), [`goldsrc_spectator_camera.md`](goldsrc_spectator_camera.md) |
| `ds_debug_log_gun_lowered` | `0` | R&D (#704): logs each time the first-person gun goes down or comes back up, with the demo player's clock: in a POV demo from `client.dll`'s own flag, in HLTV in-eye from `ds_spec_match_pov`'s copy with its reason (sprinting, prone transition, crawling, in the air, on a ladder). In a POV demo it reads `client.dll`'s own lowering sum (`g_ihidexhair`), not the gun that is drawn, so it misses POV's lowering on a jump or crouch-jump: check the drawn frames before calling a POV-vs-HLTV difference real | `goldsrc-hooks/src/gun_log.rs` |
| `ds_debug_log_spectator_target` | `0` | logs who the spectator HUD thinks is being followed next to the entity the engine renders a viewmodel for, whenever either changes (issue #206) | `goldsrc-hooks/src/spectator_target.rs` |
| `ds_hud_hide_scoreboard` | `0` | stops a POV demo's recorded TAB presses from putting the scoreboard over the shot | [`goldsrc_scoreboard.md`](goldsrc_scoreboard.md) |
| `ds_sound_mute_voice_commands` | `0` | silences "fire in the hole!" and the rest, without touching the game's own `.wav` files; subtitles and speaker icons still show | [`goldsrc_hud_suppression.md`](goldsrc_hud_suppression.md) |
| `ds_sound_mute_victory_music` | `0` | silences the victory music a map plays to everyone when a team wins the round, without touching the game's `.wav` files or the demo; every other sound plays, the capture announcements too (`ds_sound_mute_flag_capture`). It acts on the next one the server sends, so music already playing finishes. It reads each map's own victory music from the map as it loads (what its round-end wiring plays, `no_winner.wav` for a round with no winner included), so a custom map with its own file names is muted too; a list of 37 file names from the 250 maps in both movie installs also applies, for a map it can't read. dod_vicenza's `uswin` / `germanwin` are also placed as ambient sounds there, and are its victory music too (#284) | `goldsrc-hooks/src/map_sounds.rs` |
| `ds_sound_mute_flag_capture` | `0` | silences the point-captured announcements a map plays, and also the objective-secured ones some maps play the same way (dod_escape's `usobjectivesecure`), without touching the game's `.wav` files or the demo; every other sound plays, the victory music too (`ds_sound_mute_victory_music`). It acts on the next one the server sends. It reads each map's own capture sounds from the map as it loads (its control points' sound settings), so a custom map with its own file names is muted too; a list of 61 file names from the 250 maps in both movie installs also applies, for a map it can't read (#284) | `goldsrc-hooks/src/map_sounds.rs` |
| `ds_sound_restore_gunshots` | `0` | plays the gunshots a demo fired but has no sound for, with their sound, muzzle flash, tracer and impact, from the weapon's own fire code. It picks how by what is playing (#1036). **HLTV demos:** every player's rounds with no fire event, found from the shooter's body restarting its fire animation (about 60% of rounds in some recordings). **POV demos, other players:** the same, for every player in the recorder's view; about 1 in 7 of their rounds has no fire event (14% over 361 demos from 27 recorders). **POV demos, the recorder:** their own shots the server fired but their game never predicted, found from the clip count the server sends them (`CurWeapon`), about 1 shot in 360; it plays a little over half of them and leaves the rest silent rather than risk doubling a shot (#1029). A round whose own sound arrives plays only that, and a real empty-gun press is left as it is. Live play is unaffected. `2` also logs every restored round. Not part of `ds_spec_match_pov` (it was until #1036): a config that turned that off to silence restored gunshots needs this at `0` too | [`goldsrc_hltv_missing_gunshots.md`](goldsrc_hltv_missing_gunshots.md), `goldsrc-hooks/src/pov_recorder_shots.rs` |
| `ds_sound_headshot_farther` | `0` | a headshot's sound (`player/helmet_hit.wav`) fades half as fast with distance, so it is heard twice as far away, without touching the game's `.wav` files or the demo. The game plays it from the hit player, silent from 1250 units on; with this on, from 2500 (at 570 units it is about 2-3 dB louder, at 1250-1500 it goes from silent to clearly heard). The sound can't be made louder than full volume, only to fade less. A POV recorder's own head hits play at full level either way, so they don't change. It comes from DoD's client (the `bodydamage` event), not the server, so `ds_debug_log_server_sounds` doesn't show it; `ds_debug_status` counts them | `goldsrc-hooks/src/headshot_sound.rs` |
| `ds_sound_headshot_pov_farther` | `0` | with `ds_sound_headshot_farther` on, only the headshots the POV player makes carry farther: the POV recorder, or the player an HLTV demo watches in first person. Everyone else's play at the game's distance, so far-off kills by other players don't sound across the map (#1353). A headshot is paired with its kill feed line (`DeathMsg`), which names the shooter; a head hit that doesn't kill, or whose kill line comes a frame late (about 1 in 20), plays at the game's distance. `ds_debug_status` counts the ones it left | `goldsrc-hooks/src/headshot_sound.rs` |
| `ds_sound_headshot_louder` | `0` | `1`-`3`: plays a louder copy of the headshot sound, since the engine can't play one above full volume. 1 is 2.13x through a limiter (+2.5 dB), 2 is 6x through it (+3.8 dB, the quieter tail comes up most), 3 is 3x hard-clipped (+7.2 dB, with some crunch, the same as the boosted copy players swap in by hand). Studio writes the three into `dod_addon\sound\dodstudio\` at every launch from the install's own `sound\player\helmet_hit.wav`, so no Valve audio ships with it; a launch without Studio or without `-addons` plays the game's own, and `ds_debug_status` says so (#1353) | `native/src/headshot_louder.rs`, `goldsrc-hooks/src/headshot_sound.rs` |
| `ds_sound_headshot_pov_louder` | `0` | with `ds_sound_headshot_louder` on, only the headshots the POV player makes play louder, paired with the kill line as `ds_sound_headshot_pov_farther` is. Independent of it, so everyone's can be louder while only the POV player's carry far, or the other way round (#1353) | `goldsrc-hooks/src/headshot_sound.rs` |
| `ds_hud_hide_crosshair` | `0` | hides the crosshair and keeps it hidden, which the stock `crosshair` cvar can't do because `CHud::Redraw` forces the value back every frame | [`goldsrc_crosshair.md`](goldsrc_crosshair.md) |
| `ds_hud_ignore_pov_map_keys` | `0` | while a POV demo plays, the recorder's `+map` and `+mapzoom` presses do nothing (#1441). The map never draws in POV playback, but each press cycles the viewer's `_cl_minimap` (0, full map, minimap), which then hides the crosshair and the flag row (full map) or moves the kill feed down (minimap), and stays so for every later demo of the session; a stepped seek across the presses could run any number of them. `-map` and `-mapzoom` pass as before, and live play and HLTV demos are unchanged. Read at each press, so it can be switched mid-demo. Either way, a POV demo that starts with `_cl_minimap` not 0 says so in the console and the hook log, naming `_cl_minimap 0`. `GOLDSRC_HOOKS_POV_MAP_KEYS=0` leaves the commands unwrapped for the session | [`goldsrc_dod_quirks.md`](goldsrc_dod_quirks.md), `goldsrc-hooks/src/pov_map_keys.rs` |
| `ds_hud_hide_weapon_list` | `0` | with `hud_fastswitch 1`, keeps the weapon-selection list off screen while a demo plays (#1032). A POV demo replays the player's number keys, and the game's own `SelectSlot` opens the list even with fast switch when the key's slot holds two weapons: in DoD, the grenade key after a primed grenade is caught with USE (the caught one becomes a weapon of its own beside the class's grenade). The hook skips drawing the list (one code byte in `CHudAmmo::DrawWeaponList`); the weapon still switches as recorded. With `hud_fastswitch 0` playback shows the list as the player saw it, and live play is unchanged either way. Read every frame, so it can be switched mid-demo. `ds_debug_status` gets a `weapon list:` line once it has hidden it | `goldsrc-hooks/src/weapon_list.rs` |
| `ds_hud_crosshair_scale` | `1` | draws the crosshair this many times bigger, about the screen's centre, for movies at high resolutions: a Players-table crosshair, the game's `customXHair.spr` tile, the red crosshair and the spectator's, in POV and HLTV demos and live. A tile is 64 px, so at 2560x1440 the biggest crosshair is 4% of the height without it. The bars and any border in the sheet scale too; `ds_hud_crosshair_outline_size` draws one that doesn't. At most 8; a value that isn't a positive number is 1 (#1335). With `ds_hud_crosshair_pixel_perfect 1` the art draws at exactly its own pixels at any scale, which the engine's own draw never does: it stretches each tile by a pixel and blends it (#1357, `docs/goldsrc_crosshair.md` §4) | [`goldsrc_crosshair.md`](goldsrc_crosshair.md) §4 |
| `ds_hud_crosshair_pixel_perfect` | `0` | draws the crosshair at exactly its own pixels, so at scale 1 `gl_spriteblend` does nothing to it (the bold look needs `0`). At `1` every crosshair `ds_hud_crosshair_scale` covers draws texel for pixel at any scale (#1357). With it on at scale 1 each crosshair pixel is one screen pixel, so there is nothing for `gl_spriteblend` to blend; at a bigger `ds_hud_crosshair_scale` the art is stretched again, so `gl_spriteblend 1` softens it and `0` keeps its outer edge crisp (intended, #1762); where two colours meet inside the art (a black border on a white bar), the texture's linear filtering blends them at either value. The default `0` leaves the game's own draw, which stretches the art by a pixel and blends about every second pixel; that is the draw `gl_spriteblend 0` makes bolder (its blended pixels pass the alpha test at full strength, so a 1 px line draws about 2 px thick), so `gl_spriteblend` works as stock, and the bold look needs it. At another scale with `0`, the game's draw is scaled about the point its middle sits on, so it stays centred and a border in the sheet stays even (#1348). Off by default because it changes the game's look (#1740) | [`goldsrc_crosshair.md`](goldsrc_crosshair.md) §4 |
| `ds_hud_crosshair_follow_dynamic` | `0` | POV demos: the red crosshair (`cl_xhair_style 0`) opens while the recorder runs, as `cl_dynamic_xhair 1` opened it when they played. The game widens the gap above 105 u/s from a velocity only its own prediction writes, and prediction does not run while a demo plays, so stock playback keeps the resting gap however fast the recorder runs. At `1`, while a POV demo plays, the hook hands the game's gap function the velocity the demo recorded for the view, for that one call; the weapon, the bipod and sandbag, grenades and rockets (a fixed 4 px) and `cl_dynamic_xhair 0` (a fixed 4 px) are the game's own as before. At `0` the gap call is the game's own. HLTV demos follow the watched player through `ds_spec_match_pov` (#308), and live play is unchanged. `ds_debug_status` gets a `POV demo red crosshair:` line while it is on in a POV demo. Off by default because it changes the demo's look (#1823); the built-in Clean clips turns it on | `goldsrc-hooks/src/pov_crosshair_gap.rs`, [`goldsrc_crosshair.md`](goldsrc_crosshair.md) §2 |
| `ds_hud_crosshair_outline_size` | `0` | draws a border this many pixels thick around the crosshair, on top of whatever the sheet has: any crosshair drawn with holes, in POV and HLTV demos and live. Its thickness is in the frame's own pixels, so `ds_hud_crosshair_scale` doesn't change it, and a crosshair whose arms reach the tile's edge still gets one. At most 8 | [`goldsrc_crosshair.md`](goldsrc_crosshair.md) §5 |
| `ds_hud_crosshair_outline_color` | `0 0 0` | the crosshair border's colour, "R G B", three whole numbers 0-255, the way the game's own con_color takes it | [`goldsrc_crosshair.md`](goldsrc_crosshair.md) §5 |
| `ds_spec_hide_bars` | `0` | hides the spectator panel while spectating, in a demo or live: the two dark bands across the top and bottom of the screen, the score, timer and player name on them, and the menu row DUCK brings up. On screen, with no capture running | [`goldsrc_spectator_bars.md`](goldsrc_spectator_bars.md) |
| `ds_spec_hud_below_bar` | `0` | while spectating, puts the objective icons, their timer, the kill feed and the minimap (`_cl_minimap 2`) just below the spectator bar, where the game pushes each down by its own share of the screen and none clears the bar (at 1280x716 the bar ends at 95 and the objectives start at 81). With `ds_spec_hide_bars 1` they go to the top, where a POV demo has them. A value typed with `ds_hud_objectives`, `ds_hud_deathmsg offset` or `ds_hud_overview_layout` still wins. Turned off, every element goes back to the game on the next frame | [`goldsrc_objective_icons.md`](goldsrc_objective_icons.md), `goldsrc-hooks/src/spectator_hud.rs` |
| `ds_spec_fix_chase_culling` | `1` | an HLTV demo's chase cameras (locked and free) draw the players and models around them (#918). The engine culls an HLTV demo's entities from `cl.simorg`, which DoD keeps on the camera in first person and free roaming but leaves wherever it was in chase: the map's origin after first person, or the free camera's last spot, so on some maps nearly every player goes missing. At `1` the camera's position is written there after `V_CalcRefdef`, main view only; no code is patched. Read every frame, so it can be switched mid-demo. `GOLDSRC_HOOKS_CHASE_PVS=0` turns it off for the session. On by default (#2042): it fixes a fault nobody would choose, not a look; a `0` in your config turns it off | [`goldsrc_spectator_camera.md`](goldsrc_spectator_camera.md), `goldsrc-hooks/src/spectator_chase_pvs.rs` |
| `ds_spec_fix_stuck_pitch` | `1` | HLTV demos: the first-person view looks up and down whatever demo played before it (#1958). DoD keeps a player's stance and, for the death cam, their killer's number in one variable (`g_iUser3`), an HLTV demo never sends it and nothing clears it between demos, so a POV demo that ended with its recorder dead, killed by the player in slot 3, left every HLTV demo after it looking level (the game reads 3 as a deployed mortar) until the game restarted. Other values left over give the watched player's machine gun its deployed firing animations (2) or turn DoD's particles away from the camera (any). A leftover overwritten while a POV demo loads as HLTV, or a jump past an HLTV demo's end, could also throw the first-person pitch far off; that is stopped too. At `1` the value is cleared while a demo plays as HLTV, as it is in a game that has played no POV demo; the auto-director's second target, which shares the variable, is kept for the chase cameras. A POV demo played as POV and live play are not touched; one played with `dem_forcehltv 1` counts as HLTV. On by default: a view stuck level is a fault nobody would choose, not a look. Read every frame; `0` is the stock game, and a value already cleared stays cleared | [`goldsrc_spectator_camera.md`](goldsrc_spectator_camera.md), `goldsrc-hooks/src/spectator_stuck_pitch.rs` |
| `ds_spec_hide_text` | `0` | hides the two lines the game prints when the view becomes a spectator camera: the camera mode's name, centred just above the bottom bar ("Locked Chase Cam", "Free Chase Cam", "Free Look", "First Person", `#Spec_Mode1`..`4`), and the green "Press DUCK for Spectator Menu" (`#Spec_Duck`). Both show in a POV demo when the player dies, and in HLTV when the camera mode changes. The mode name comes twice, from the game itself and as a `TextMsg` the server sent; both go. Every other centre-print and HUD message still shows. A line already on screen when it's turned on stays until it times out (#677) | `goldsrc-hooks/src/spectator_text.rs` |
| `ds_spec_lock` | `0` | HLTV demos: the camera stays on the player being watched when they die. Without it the game moves to the next player four seconds later. The viewer's own keys still change player | [`goldsrc_spectator_camera.md`](goldsrc_spectator_camera.md) |
| `ds_spec_deathcam` | `0` | HLTV demos: when the player being watched in first person dies, the view becomes the death cam their own recording shows, the camera 64 units behind their body pulling back and turning to the killer, with no gun, for 2.4 s; then it is the game's own view from their eyes again until they respawn. Without it the game rolls the dead player's eye view 80° and the dropped weapon fills the clip. A switch of its own, not part of `ds_spec_match_pov`: a movie wants it, a shoutcast following the fight does not. Stands down in a POV demo (`goldsrc-hooks/src/spectator_deathcam.rs`) | [`goldsrc_spectator_camera.md`](goldsrc_spectator_camera.md) |
| `ds_hud_overview_players` | `0` | which players get an icon on the overview map: `0` the game's own (the team of the player being watched), `1` everyone, `2` only the other team, `3` only the player being watched (the recorder in a POV demo), `4` nobody. Applies where the game draws the overview map, which today means HLTV demos only: a POV demo shows no overview at all, alive or dead (#897) | `goldsrc-hooks/src/overview_players.rs` |
| `ds_player_overrides` | `0` | sprays and crosshairs in demos follow Studio's Players table (Configuration > Players, #428); 0 leaves both to the game. Studio sets it from the tab's "Use in the game" box when it starts the game, a review or a batch, and sends it to a running game when the box changes. A flip reaches the crosshair on the next frame, and sprays loaded after it: a spray already on a wall keeps its texture, so reload the demo to compare | `goldsrc-hooks/src/player_overrides.rs`, `player_crosshair.rs`, `spray.rs` |
| `ds_view_follow_cl_bob` | `0` | a POV demo bobs the view and the gun by the `cl_bob` (and `cl_bobcycle`, `cl_bobup`) set now, as live play and an HLTV demo watched in first person do (#359, #889). At `0` a POV demo shows the bob it recorded, the recording player's own settings (DoD's default `cl_bob` is `0.005`; some recorders had `0`), because the engine replaces the view `client.dll` works out live with the recorded one (HLTV demos already follow the cvars). At `1` the recorded bob is swapped for the live one the way DoD bobs: the view sideways, the gun forward and tilted (pitch, yaw and roll), never up; the rest of the recorded view stays. The bob's cycle runs on the demo's clock (the demo player's world clock under `viewdemo`, the recorded client time under `playdemo`), not on the client's own timer since launch, so every capture of the same moment sways the same way and two passes of one clip line up. While the recording player is dead or spectating someone, the recorded view is left alone. Called `ds_view_use_cl_bob` until #1847 (0.2.0 and 0.2.1): Studio's own lists move to this name by themselves; a `ds_view_use_cl_bob` line in your own `.cfg` still works as a deprecated name: it sets this one and prints `ds_view_use_cl_bob is deprecated: it now sets ds_view_follow_cl_bob. Use the new name.` in the console (#1877), and the Commands tab names it with its new name only in the configs the game runs at start or Initial Commands `exec` (see "Renamed since" below) | `goldsrc-hooks/src/pov_live_bob.rs` |
| `ds_debug_log_view_bob` | `0` | logs `ds_view_follow_cl_bob`'s numbers every frame: in a POV demo the demo clock, the live bob on it and the bob the client worked out itself, the recorded bob, why a frame was left alone, and the gun's place relative to the camera; in an HLTV demo watched in first person the same for the live view, to compare. With `ds_view_hide_screen_shake 1`, also each POV frame inside a shake (a `shake` line): the eye's height over the body as recorded, as the live view has it, the recorder's stair smoothing and whether it came from the demo's recorded frames (`body` when only the body, not the recorded eye, was on their path) or the rendered ones, and the height drawn (#1745); when a shake's message came in and what window it opened, a message that came too late, a clock that jumped, and each frame left alone because the camera is on no one's eye (#2456) | `goldsrc-hooks/src/pov_live_bob.rs`, `goldsrc-hooks/src/screen_effects.rs` |
| `ds_debug_log_server_sounds` | `0` | logs every sound the server sends (`svc_sound`, `svc_spawnstaticsound`): its entity, channel, file name and flags, and whether it played or which of `ds_sound_mute_victory_music` / `ds_sound_mute_flag_capture` muted it, and whether the name came from the map (`(map)`) or the fixed list (`(list)`). Each map's own count is logged as it loads, and `ds_debug_status` shows the current one | `goldsrc-hooks/src/map_sounds.rs` |
| `ds_debug_record_frame_times` | `0` | times every frame the game draws while `1` (from `HUD_Frame`, two atomic stores a frame); back at `0` it prints the frame count, average fps, 1% and 0.1% lows (from the 99th and 99.9th percentile frame times) and the longest frame, and writes every frame's time in microseconds to `%APPDATA%\dod-studio\frame_times.txt` on a thread of its own. Studio's OBS capture test turns it on for each test clip (#646) | `goldsrc-hooks/src/frame_times.rs` |
| `ds_debug_hang_report_seconds` | `20` | when the game draws no frame for this many seconds, logs where its engine thread is stuck and saves a minidump. A watchdog thread checks a counter `HUD_Frame` bumps; on a stall it suspends the engine thread for the copy of its registers and stack, resumes it, writes a `HANG:` block to the hook log (where it stopped as `module+offset`, the `ebp` chain, the return addresses on the stack, each followed by `in <function>+0x..` where the project has named that function in the build running: the hand-checked `hw.dll` functions of both engine builds and `client.dll`'s exports, `goldsrc-hooks/tools/hang_names.py`, #1406) and a dump to `%APPDATA%\dod-studio\logs\dumps\` (the newest 5 kept), once per stall, then a `HANG-END:` line if frames come back. A stall where the engine is still loading textures (a texture within the last 5 s; the first map with HD textures can take 30 s or more, #1557) is a long load, not a hang: it gets one `SLOW-LOAD:` line (textures so far, how long since the last) and a `SLOW-LOAD-END:` line, no stack and no dump. It becomes a hang (`SLOW-LOAD:`, then the `HANG:` block, then `HANG-END:` if frames come back) when no texture arrives for the threshold, or when the stall lasts 6 thresholds. While Studio reads the game's events pipe (a capture batch), a reported hang also goes to Studio as `GAME_FROZEN`, and its end as `GAME_RESUMED`, so the Capture page warns that the game may be frozen; a slow load, a debugger and `ds_debug_hang_test` send nothing, and the batch is never ended for it (#2388). It never ends the game. `0` turns it off, the warning too; 1 to 3600 is the threshold. 20 s sits above the longest demo and map load without HD textures measured on both builds. `tools/crash_report.py` lists the freezes with the crashes, and a session that ended inside a slow load. No hang is reported while a debugger is attached | `goldsrc-hooks/src/hang.rs` |
| `ds_capture_run_in_background` | `0` | the game runs at full speed while another window is in front. The engine otherwise waits up to 20 ms for input every frame while it isn't the active app (`CEngine::Frame` calls `SleepUntilInput` when `IsActiveApp` is false), about 45 frames a second, which slows a capture batch's fast-forward between clips 5-8x; this skips that wait. A menu left in the background keeps drawing at full speed while it's on | `goldsrc-hooks/src/run_in_background.rs` |
| `ds_capture_stay_behind` | `0` | the game window stays behind the other windows while it records: HLAE no longer brings it to the front, topmost, for every recording. A minimised game records black frames (its window owns no pixels), so while this is on a minimise parks the game off-screen instead: restored without being activated and moved left of the whole desktop, same size, taskbar button kept (#723). Activating it (its taskbar button, alt-tab) or turning this off moves it back where it was. Studio turns it on for every batch unless Keep the Game Behind Your Windows While Capturing is off | `goldsrc-hooks/src/hlae_window.rs` |
| `ds_hud_overview_team_marker` | `0` | which camera icon marks the player being watched on the overview map: `0` the game's own, `1` their team's in HLTV too, `2` none. `1` uses `allies_camera.spr` / `axis_camera.spr` / `brit_camera.spr` instead of `spec_camera.spr`, by the watched player's team (#907), and keeps `spec_camera.spr` while the camera follows nobody (roaming, free overview); DoD Studio's bordered ones go in `dod_addon/sprites`. `2` works in POV and HLTV, so `spec_camera.spr` needs no blanking, and the player icons stay (#677). In demo playback the game draws the overview map only in HLTV demos today (#897) | `goldsrc-hooks/src/overview_marker.rs` |
| `ds_hud_overview_hide_speaker` | `0` | leaves the speaker icon (`mapsprites/speakerIcon.spr`) off the players' icons on the overview map, so the sprite needs no blanking; the player icons stay, unlike `ds_hud_overview_players 4`. What makes the game draw it (a player talking or using a voice command) is a guess (#677) | `goldsrc-hooks/src/overview_speaker.rs` |
| `ds_view_hide_headshot_red_screen` | `0` | POV demos: drops the red screen flash (a server `ScreenFade` of (128,0,0) at alpha 200, flags 0) that comes with every hit on the player's head hitbox, fatal or not, grenades included (#606). The black fades (the clear at respawn, the end of the map) still play | `goldsrc-hooks/src/screen_effects.rs` |
| `ds_view_hide_screen_shake` | `0` | POV demos: drops every server `ScreenShake`, which in DoD demos is the blast shake from a grenade going off nearby (amplitude 16 for 1 s; no WSOD25 map has an `env_shake`) (#606), and takes the shake the recorder's client already put into the recorded view back out of it (#910), keeping the recorder's own stair steps and duck taps as recorded: the stair smoothing their client drew is worked out again on every recorded frame, read out of the demo file on a thread of its own when the demo starts (4-6 MB a demo), and on the rendered frames until that read is done (a capture batch on the original demos waits for it). Each render's place in the recording is found by the body and the recorded eye together, since `playdemo` draws a few recorded frames behind the time it names and a body that stands doesn't tell (#1765). A shake felt while watching a teammate in first person is taken out as well; other spectator cameras are left alone (#2456) (#1745) | same, `goldsrc-hooks/src/stair_smoothing.rs` |
| `ds_view_show_own_blood` | `0` | POV demos: shows the recording player's own blood when they're hit, which the game skips this close to the camera. DoD draws no blood puff closer than 32 units to the view (`EV_BloodPuff`), and the recorder's own wounds land a few units below the eye, so the demo has them (25-58 per demo in 6 demos from 6 recorders) and the game never draws them; a puff 27 units away drew at 60 fps and not at 300, by chance (#1018). The value picks the cut: `0` the game's own 32, `1` 24, `2` 16 (most sprays, without the blocky close-ups), `3` 8, `4` 0 (everything; under about 16 units a puff covers a third of the screen with blocky pixels and a pale haze). Switches live; a value past 4 gives 4, below 0 gives 0, with a console line. Only the blood-puff cut changes (#1035) | `goldsrc-hooks/src/own_blood.rs` |
| `ds_view_gun_fov` | `0` | draws the gun (the first-person viewmodel, in a POV demo or watching in-eye) at its own field of view while the world keeps the view's, so a wide `fov` or `mirv_fov` no longer stretches the gun and pushes it away (#1407). `0` leaves the gun on the view's projection, as the stock game draws it; `10` to `170` is the gun's FOV, read as the engine reads `fov` (across the view's width; on the 25th Anniversary with `gl_widescreen_yfov 1` and a view wider than 4:3, a 4:3 view's FOV widened for the screen), so `90` draws it as stock at `fov 90`. A lower value draws a bigger gun. While a sniper scope is zoomed in, the gun draws as stock, zooming with the world (the scope is DoD's only zoom; under a `mirv_fov` that holds the world unzoomed, the gun keeps its set FOV too). What the game draws at the gun but in the world stays where the view's FOV puts it: the muzzle flash, the ejected shells and the tracers, so with a gun FOV far from the view's the flash sits off the barrel (`mirv_fov 110` with gun 70: up and to the left of the tip; with gun 90, a little off). #1940 is moving them onto the drawn gun. Neither the game nor HLAE has a viewmodel FOV (`mirv_fov` sets the whole view's). It points `R_RenderView`'s one call to `R_DrawViewModel` at a wrapper that rescales the projection's two focal terms around the real call (both builds; HLAE's detour on `R_DrawViewModel` still runs). Switches live; a value out of range is clamped with a console line | `goldsrc-hooks/src/gun_fov.rs` |
| `ds_view_fix_dark_sprites` | `1` | with `gl_spriteblend 0` already set when the game first loads a sprite, the crosshair and other sprites draw dark, dotted and pixelated until the game restarts (#467): `GL_Upload32` skips the edge-colour bleed at 0 and the engine keeps each uploaded sprite for the session. At `1` the bleed always runs, as at the engine's default `gl_spriteblend 1` (two code bytes, both builds); the draw-time `gl_spriteblend` is untouched. Reaches only sprites loaded after it is set, so set it before the first demo, in `autoexec.cfg`: a demo named on the launch line loads before `config.cfg` runs; turning it off leaves sprites already loaded as they are. `GOLDSRC_HOOKS_SPRITEBLEND_FIX=0` leaves the code alone for the session. On by default (#2042): it fixes a fault nobody would choose, not a look; a `0` in your config turns it off | `goldsrc-hooks/src/sprite_blend.rs`, [`goldsrc_crosshair.md`](goldsrc_crosshair.md) |
| `ds_hud_show_scope` | `0` | shows the sniper scope while a demo plays. The game turns it off for playback (`CHudScope::DrawTriApiScope` skips its draw when `IsPlayingback()`). A POV demo shows the recorder's own scope whenever they zoomed. Watching in-eye, the game always picks the Springfield's scope; with this on it is the watched player's rifle: the scoped K98 and scoped FG42 get `scope_k43`, the Springfield `scope_spring`, the scoped Enfield `scope_enfield` (that one only when the game's scoped-weapon flag is set, which an HLTV viewer may not have). Still only while the view is zoomed (#307). The round scope keeps its size and everything outside its frame is black, at any FOV: DoD sizes the frame for the view it expects, so `gl_widescreen_yfov 1` (25th Anniversary) or a wider `mirv_fov` used to show the map around it; demos only, live play keeps the game's own scope (#799). Off by default, so a demo shows no scope, as the game plays it (#1770); `ds_hud_show_scope 1` or the built-in Clean clips profile turns it on | `goldsrc-hooks/src/demo_scope.rs`, `goldsrc-hooks/src/demo_scope/fill.rs`, [`goldsrc_hud_elements.md`](goldsrc_hud_elements.md) |
| `ds_spec_show_player_info` | `0` | HLTV demos only (POV demos draw nothing): `0` off, `1` the name, `2` a health bar, `3` both, over each player's head: every player the game draws that frame except the player the camera watches in-eye, so through walls too. The name is the scoreboard's (`ds_player_change_name` included), in a light tint of their team's kill-feed colour on a translucent box; the bar goes green to red from `client.dll`'s own `g_PlayerExtraInfo` health and sits under the name when both are on (#1130, a prototype: the look is not settled) | `goldsrc-hooks/src/nameplates.rs`, [`goldsrc_player_info.md`](goldsrc_player_info.md) |
| `ds_player_hide_hand_signals` | `0` | replaces any `hs_*` body sequence (the nod, the point, the wave -- players miming their own voice commands) with that player's last ordinary one, for everyone in view | [`goldsrc_hltv_animation_fix.md`](goldsrc_hltv_animation_fix.md) §12 |
| `ds_player_fix_model_flicker` | `1` | player models hold still from the frame an HLTV demo's clock steps back until it passes the last frame they were drawn on (one frame at normal speed, a few at 1/4 speed). The step back otherwise turns a strafing player's model round for that frame, several times a second, so their upper body flickers (#927). It happens under `viewdemo` at a frame rate above the demo's packet rate. A switch of its own, not part of `ds_spec_match_pov`: it is a bug in how the game draws a model, which HLTV only shows more often, not a difference in what an HLTV demo records. Acts only while a demo plays as HLTV: stands down in a POV demo, where the clock (almost) never steps back, and in a live game. On by default (#2042): it fixes a fault nobody would choose, not a look; a `0` in your config turns it off | `goldsrc-hooks/src/strafe_twitch.rs`, [`goldsrc_dod_quirks.md`](goldsrc_dod_quirks.md) |
| `ds_hud_hide_command_menus` | `0` | hides the command menu (X) and the voice-command menus (C, V and B) a POV demo's player opened. The command menu is the one `+commandmenu` opens, built from the viewer's own `dod/commandmenu.txt`, where the hand signals are; the three voice-command menus are `voice_menu1`-`3`, which the server sends as `ShowMenu` with the nine `#Menu_*Voice*` keys. The keys are the game's defaults. A hidden voice menu still takes the recorded number presses, so weapon switches replay as recorded; other `ShowMenu` text menus (server plugin menus and votes) still show, unless `ds_hud_hide_plugin_text` is on. While on, none of the four shows in live play either. Turning it on or off with a voice menu up hides or shows it at once. Called `ds_hud_hide_voice_menus` in 0.2.0 and 0.2.1; that name still works, as a deprecated one (see "Renamed since" below) | `goldsrc-hooks/src/voice_menus.rs` |
| `ds_hud_hide_mg_hint` | `0` | hides the machine gun's "Deploy your machine gun to Reload!" prompt, the game teaching the recording player (#342): the one call that queues it goes to a filter that drops it, and server centre text, which goes another way, still shows (that is `ds_hud_hide_center_text`'s). Off by default, so a demo shows it as the game does (#1770); the built-in Clean clips profile turns it on. Applies in live play too. Called `ds_hud_hide_hints` until #1819, when it also hid the auto-help hint box: the box has `ds_hud_hints_follow_ah` now (next row). The old name in Studio's own lists moves to this one, which hides the MG prompt but no longer the hint box: set `ds_hud_hints_follow_ah 1` and `_ah 0` for that. A `ds_hud_hide_hints` line in your own `.cfg` sets nothing now (unlike the other renamed `ds_` names it is not passed on, since its meaning changed, #1877) and prints `ds_hud_hide_hints is now ds_hud_hide_mg_hint`, with how to hide the hint box (`ds_hud_hints_follow_ah 1` and `_ah 0`), in the console (#1857); the Commands tab names it with its new name | `goldsrc-hooks/src/mg_reload_hint.rs` |
| `ds_hud_hints_follow_ah` | `0` | lets the viewer's own `_ah` decide whether a demo shows its recorded auto-help hints: with it on, `_ah 0` hides the hint box with a soldier's head in the top-left corner that a POV demo shows wherever its player recorded with `_ah 1`. In stock playback the viewer's `_ah` has no say: `client.dll` registers `_ah` and never reads it (it only rides in userinfo to the server, which decides whether to send a hint), and the hint is a flagged `HudText` message in the demo. While this is on, a demo plays and `_ah` is `0`, the hook stubs `DoDViewport::ShowHintMessage`, the one thing that opens the box, so ordinary `HudText` (map text, DoD's prompts) still shows; setting `_ah 0` or turning this on mid-demo also closes a hint already on screen. Off by default, so a demo shows its hints as recorded, whatever `_ah` says (#1819, "Stock look by default"); with it on, `_ah 1`, the game's default, shows them too. Live play is untouched (the server already obeys `_ah`). The game saves `_ah` to `config.cfg` and sends it to servers, so `_ah 0` turns hints off in live play too. `ds_debug_status` gets an `auto-help hints:` line once it has hidden them | `goldsrc-hooks/src/hint_panel.rs` |
| `ds_hud_hide_teammate_info` | `0` | POV demos: hides the line under the crosshair that names the teammate the recording player aims at and gives their health (`Name (100)`). Nothing else ever shows there: the game draws it only for a living POV player aiming at a teammate, never for an enemy, and never in an HLTV demo or while spectating. `hud_centerid` only moves the line. The team icon over teammates' heads is a different thing (`cl_identiconmode 0` hides it). Stubs the status bar element's `Draw` (#342) | `goldsrc-hooks/src/teammate_info.rs`, `goldsrc-hooks/src/hudelement.rs` |
| `ds_hud_chat_move_up` | `0` | draws the in-game chat this many pixels higher; a negative value draws it lower (part of #266). The game puts the chat's first line at a y it works out for every chat message: the screen height less 2.75 times a HUD font's height (room for the HUD's number row) and 5.5 chat line heights, or, while spectating, the top of the spectator bar less 4 px and the same 5.5 lines. The one call that works it out (`client+0x46137`) goes to a function of ours that subtracts the setting, so the chat follows the spectator bar as stock and only the chat moves: the drawer it shares with other text takes its x and y as arguments. A change also moves a chat already on screen, on the next frame. Rounded to whole pixels, at most 4096 either way. `0` puts the stock call back; a game that never sets it is never written to. Demos and live play alike; in live play the `say:` line you type on stays where it is (the game places it without this y). Once set, the call is checked every frame, and a call another tool has hooked there is left alone: `ds_debug_status` then says it is not applied, and why. `ds_debug_status` gives the y the first line starts at now and the game's own, or, before the game's first chat message, that the chat is not drawn yet (#2001). HLAE's recorded frames show the chat where it is drawn, so a capture gets the moved chat too. The pattern is checked by `goldsrc-hooks/tools/verify_chat_position_offsets.py` | `goldsrc-hooks/src/chat_position.rs` |
| `ds_hud_hide_map_text` | `0` | hides the text a map puts on screen itself -- the `dod_anzio` mortar warning, the round result -- by matching each `HudText` message against the `message` strings the loaded map's own entities declare. DoD's own prompts on the same channel (`#Clan_allies_ready` and friends) still show. Reads the map's BSP once per level | `goldsrc-hooks/src/map_text.rs` |
| `ds_hud_hide_clan_text` | `0` | hides all of DoD's clan-match text: the warm-up and ready rules, "Warmup Mode" on the left, the countdown to the match and "MATCH IS LIVE!". Drops the `#clan_*` `TextMsg` keys, swallows `ClanTimer` (which draws both the countdown and "MATCH IS LIVE!") and clears `GameRules`' warm-up flag. Turning it off mid-countdown brings the countdown back at once; turning it on mid-countdown removes "Warmup Mode" and the countdown at once (#618). Leaves everything else alone, round-start text included | `goldsrc-hooks/src/clan_text.rs` |
| `ds_hud_hide_center_text` | `0` | hides the text the server prints in the middle of the screen, whichever way it sends it: every `TextMsg` to `HUD_PRINTCENTER` (destination 4), such as match plugins' `print_center` countdowns and notices, and the engine's own `svc_centerprint`, which `hw.dll` draws itself (one call in its handler becomes `nop`s, per engine build). Chat, joins and leaves (destination 3) still show. Turning it on also ends a `TextMsg` centre line showing at that moment; an engine one stays for its last `scr_centertime`. Takes the server's copy of the spectator camera mode's name too, but not the game's own (`ds_spec_hide_text` hides both); doesn't reach the clan countdown (`ds_hud_hide_clan_text`) (#677) | `goldsrc-hooks/src/center_text.rs`, `goldsrc-hooks/src/engine_center_print.rs` |
| `ds_hud_hide_plugin_text` | `0` | hides what server plugins put on screen: their coloured HUD messages (`set_hudmessage`/`show_hudmessage`: KTP's "Match Pending" and ready lists, practice-mode banners, stats lines) and their menus (AMX Mod X menus and votes: every `ShowMenu` text menu but DoD's voice-command menus, which are `ds_hud_hide_command_menus`'). The HUD messages arrive as `TE_TEXTMESSAGE`, which the engine hands to every `HudText` handler, so no message hook can drop them: one call in `hw.dll`'s `TE_TEXTMESSAGE` handler goes through a filter instead, per engine build. A line the loaded map declares on its own `game_text` still shows, and so does everything on the `HudText` message itself (map text, DoD's prompts). A line already on screen fades out on its own (#677). A hidden menu still takes the recorded number presses, so they don't switch weapons. Turning it on or off with a menu up hides or shows it at once. It was `ds_hud_hide_server_text` before #342 | `goldsrc-hooks/src/plugin_text.rs`, `goldsrc-hooks/src/voice_menus.rs` |
| `ds_demo_ex_interp_max` | `100` (the engine's own ceiling) | raises the engine's clamp on `ex_interp` above its stock 100 ms ceiling, for smoother entity motion between snapshots; refuses `<=50` or `>1000`. Mechanism live-proven on pre-Anniversary, no specific value settled on yet. On the 25th Anniversary build (where HLTV demos already get 200 ms) any value but the default sets both paths | [`goldsrc_ex_interp.md`](goldsrc_ex_interp.md) |
| `ds_hd_enabled` | `1` if there's a `dodstudio_hd` folder (in `dod_addon`, or `dod` for an install built before #415), else `0`; `GOLDSRC_HOOKS_TEXTURE_HIRES=1`/`0` at launch overrides | HD textures on/off: map textures, model skins, sprites (world and HUD, #728), decals, detail textures and skies from `dodstudio_hd`, and player sprays from PNGs in `logos` (`ds_player_spray`). `ds_debug_status` counts each kind's loads and replacements (HUD sprites apart from world sprites). A change applies to what loads next -- walls, detail and skies from the next map, models, sprites and decals already loaded after a restart. Turning it on in a session that started off installs the hook then | `goldsrc-hooks/src/texture_hires.rs`, `goldsrc-hooks/tools/hd/README.md` |
| `ds_hd_style` | `ultrasharp` | which `dodstudio_hd/<type>/<style>` folder to use; a name with no folder means originals (plus `overrides`). Same timing as `ds_hd_enabled` | same |
| `ds_map_allow_shaders` | `0` | 25th Anniversary only: lets the engine draw map surfaces through its own GLSL shaders (`platform/gl_shaders/fs_world.frag`) during demo playback. The engine gates them on `sv_allow_shaders`, which a demo can never turn on: the console refuses it in multiplayer and every demo load resets it to 0. This writes 1 into it while a demo plays. Needs `gl_use_shaders 1` too. `gl_reloadshaders` recompiles the files live. Does nothing on the pre-Anniversary engine, and turning it on there says so in the console | `goldsrc-hooks/src/world_shaders.rs` |
| `ds_map_weather` | `0` | rain or snow on any map, or none (needs `cl_particlefx 2`): `0` the map's own, `1` rain, `2` snow, `3` none. For moody intro and outro shots, clean shots on rainy maps (anjou, donner), and the same weather across clips from different matches. DoD's client keeps one weather type, read from the map's `info_doddetect` at each load (28 of the movie installs' maps set one: 20 rain, 8 snow); this points the weather updater's read of it at a value of its own, so the map's own value is never written and needs no re-applying after a map load, and `0` puts the read back. 1 and 2 are the game's own numbers for rain and snow. The game draws weather only with `cl_particlefx 2` (a console line says so when it is lower) and only under open sky, as on a rainy map; it spawns by game time (rain every 0.3 s, snow every 0.7 s), so 300 fps gets the same density as 60. A forced rain falls in the map's own wind, which is none on most maps: `ds_map_wind` sets it. Switches live; a value past 3 gives 3, below 0 gives 0, with a console line (#1129) | `goldsrc-hooks/src/map_weather.rs` |
| `ds_map_wind` | `0` | the wind that blows rain, snow and smoke: `"<x> <y>"` in units a second along the map's x and y axes (`ds_debug_position` shows which way they run), `"0 0"` calm, `0` or empty the map's own. For rain that slants, smoke that drifts, or a calm on a windy map. DoD's client keeps one wind, `CDoDParticle::m_vGlobalWind` (`client+0x196c60`), set from the map's `info_doddetect` (`detect_wind_velocity_x/y`) at each load: of the movie installs' maps, 17 set a wind (`25 25` on all but one) and the rest none. Each rain drop, snowflake, muzzle and bazooka smoke puff, leaf and map smoke-shooter puff gets it added to its velocity once, as it is made, so a new wind reaches every particle made after it and one already in the air keeps its own. Like `ds_map_weather`, this points the six reads of it at a vector of its own, so the map's value is never written and `0` puts the reads back; the log names each map's own wind as it loads, and `ds_debug_status` shows both. A value that isn't two numbers keeps the map's own, with a console line. Rain streaks lean with the wind (they are drawn along the drop's velocity): at `1500 0` or `0 1500` the lean is plain to see, and the two lean opposite ways; a map's own `25 25` barely shows. A forced wind stays through a map load | `goldsrc-hooks/src/map_wind.rs` |
| `ds_map_run_cfgs` | `1` | before a demo's map loads, runs `dodstudio_maps\all_maps.cfg` and then `dodstudio_maps\<map>.cfg` (for example `dodstudio_maps\dod_anzio.cfg`), from `dod_addon` (with `-addons`) or `dod`, each only when it exists. For settings that differ by map, such as `brightness` and `gamma`: put the values every map starts from in `all_maps.cfg` and only a map's differences in its own file, so one map's values don't carry over to the next. A server runs `<map>.cfg` and (25th Anniversary) `maps\<map>_load.cfg` when it loads a map, but demo playback has no server, so those never run for a demo; and Studio's per-demo commands run after the map has loaded, when `gamma` only partly reaches it (textures were uploaded with the old value). This runs from `playdemo` and `viewdemo` (a batch uses `viewdemo`), not for a demo named on the game's command line, and a demo that changes map partway keeps the first map's values. The hook log names the cfgs that ran | `goldsrc-hooks/src/map_cfgs.rs` |
| `ds_map_apply_lighting` | `1` | as a map loads, multiplies its baked lighting inside the boxes and adds the point lights `dodstudio_maps\<map>_light.txt` lists (for example `dodstudio_maps\dod_railroad2_test_light.txt`, in `dod_addon` with `-addons`, or `dod`), to brighten a dark corner, or darken one, without editing the `.bsp` (an edited map fails every demo's map check). One box per line, `x1 y1 z1 x2 y2 z2 scale [fade]`: two opposite corners in map units (`ds_debug_position` gives the view's), the factor (above 0, at most 16; 1.5 to 2.5 suits a dark underpass) and optionally how many units outside the box the change fades out (none when left out); `//` starts a comment, and a line that isn't a box is skipped with its line number in the hook log. Where boxes overlap the later line wins. A light line, `light x y z r g b strength radius` (#1310), adds a lamp's glow: at the light a surface facing it gains `colour * strength` in lightmap units (0-255 a channel, strength above 0 and at most 4; `light 760 300 -352 255 190 120 0.6 192` is a warm lamp), falling off smoothly to nothing at `radius` (`(1 - (d/r)^2)^2`) and by how squarely the surface faces it, so the back of a wall stays dark; there are no shadows, so anything in the radius that faces the light is lit, through walls too: keep the radius inside the room. Lights add on top of the boxes, to the surface's steady light (style 0) only, so a lamp doesn't flicker with a switched or flickering light. Each luxel (one per 16 texels) is scaled by where it sits, so a box cuts a surface cleanly; colours stop at 255. The change is made in the engine's own copy of the lighting, so player models standing there are lit by it too. It shows from the next frame through the engine's lightmap rebuild, which needs `r_dynamic 1` (the default; the hook log says when it is 0). A demo of the same map that keeps the loaded map is not scaled twice. `0` puts the lighting back; `1` again (on a later frame) reads the file again. `ds_map_reload_lighting` does both in one step, for trying scales without reloading the demo (`ds_map_apply_lighting 0; ds_map_apply_lighting 1` on one console line doesn't: both run in the same frame). Both engine builds (#1312) | `goldsrc-hooks/src/map_light.rs` |
| `ds_map_fix_old_build` | `1` | a demo recorded on an older build of its map draws each brush entity (walls, doors, water, ladders, triggers) with the piece of today's map it was spawned with, and hides one today's map no longer has, so it shows no black boxes where triggers are, no solid water and no visible clip walls where the map changed (#1540). In practice these are HLTV demos: they carry no map checksum the engine checks, so such a demo plays on the installed map, and when the map's pieces were renumbered between the builds the demo's settings land on the wrong ones. Each brush entity's spawn baseline gives its bounds, which equal its own piece's (padded by one unit as the engine loads the map); a piece whose bounds don't fit is drawn as the one piece that does, ties told apart by the entity's origin, and one that fits none is hidden. Only during demo playback, POV and HLTV alike, never in live play, and nothing is changed unless at least two entities fit a piece at another number, so a demo on the map's own build is left exactly as it is, even with one brush a server resized. Render mode, amount and skin stay the demo's. Decided once per demo, on the first brush entity drawn; the hook log gives one line per demo with the counts (fit their own piece, drawn with another, hidden), and `ds_debug_status` adds how many hidden ones the engine tried to draw. Only the drawing changes: the chase camera and the client's own traces still collide with the pieces the demo names, and changed world geometry (`*0`) can't be fixed (players may clip into or float over it). Two engine behaviours it relies on were read by hand from the disassembly rather than by a verifier script: `GetEntityByIndex` returning null past the engine's entity count (pre-Anniversary `hw.dll+0xc680`, 25th Anniversary `+0x1960b0`), and the engine setting each entity's model again with every packet (pre-Anniversary `+0x11fb0`), which is why turning it off shows the demo's own pieces from the next packet. The `model_t` offsets are checked by `goldsrc-hooks/tools/verify_map_old_build_offsets.py`. Both engine builds. On by default (#2042): it fixes a fault nobody would choose, not a look; a `0` in your config turns it off | `goldsrc-hooks/src/map_old_build.rs`, `dod/src/brush_pieces.rs` |
| `ds_map_fix_dark_first_load` | `1` | pre-Anniversary only: the first demo of a session no longer plays with its lighting far too dark (#365). On by default (#1933): the wrong first map is a fault nobody would pick, and the fix only builds it from the gamma the player's own config sets, as the engine builds every later map, so it is a function fix, not one of the opt-in changes to the picture. A `0` in your config turns it off. Its map's lightmaps would be built from gamma tables made from the cvars' defaults, before `config.cfg` and `movie.cfg` ran; at `1` a detour on `GL_BuildLightmaps` has the engine's own `V_CheckGamma` refresh the tables first. Read as a map loads, so it must be on before the demo starts (a change mid-demo shows from the next map load). The 25th Anniversary engine needs none. A capture batch Studio runs with the hook needs neither it nor a primer demo: its first demo is sent over the pipe once the configs have run (#705). Measured on PRE (#1822): a demo named at launch plays dark at `0` (mean luma 74) and brighter at `1` (103, 109 with the cvar already at `1` as the game started); one sent over the pipe after start-up plays at 155 at `0`. Measured again on PRE (#1933; `ktps8w1-m00cat_soul_lenn_h1` at 25:57, a config with `brightness 10`, `lightgamma 2`, `gamma 3`): named at launch 56.0 at `1` and 68.3 at `0`, sent over the pipe 56.2, so with that config the stale first map comes out brighter rather than darker, and the fix matches the pipe-loaded demo. The fix only rebuilds the lightmaps from current gamma tables: the textures that demo loaded with the stale values stay darker, which only starting the demo after the configs have run avoids. At `0`, `ds_map_relight_on_gamma` leaves the first gamma check after a map load alone too, so the first map stays as stock builds it (#2043's review: 85.0 with the relight acting there, 95.7 stock, `solifotw-m00cat1` named at launch); a later gamma change still relights. For a demo named on the launch line, only a value in `autoexec.cfg` is in time: `config.cfg` and the configs it runs come after that demo's map (`goldsrc_dod_quirks.md`, "Command Precedence"). `GOLDSRC_HOOKS_LIGHTMAP_GAMMA=0` installs nothing for the session | [`goldsrc_dod_quirks.md`](goldsrc_dod_quirks.md), `goldsrc-hooks/src/lightmap_gamma.rs` |
| `ds_map_relight_on_gamma` | `1` | pre-Anniversary only: a `brightness`, `gamma` or `lightgamma` change rebuilds the map's lightmaps at once, as the 25th Anniversary engine does (#662). Stock pre-Anniversary keeps the lighting the map loaded with until the next map, while player models follow the change, so the players end up brighter than the world. Takes effect at the next change; can be switched mid-demo. With `ds_map_fix_dark_first_load 0` the first gamma check after a map load is left stock, so that switch still shows the stock first map. Nothing is patched until it is first on (at start-up, at its default); from then on the guard that keeps a rebuild from chaining a second polygon onto every surface stays in for the session (the engine's own `sv_cheats 0` rebuild of `lightgamma` gets it too). `texgamma` still needs a map reload. `GOLDSRC_HOOKS_LIGHTMAP_REBUILD=0` installs neither for the session. On by default (#2042): it fixes a fault nobody would choose, not a look; a `0` in `autoexec.cfg` turns it off from start-up, with nothing patched; one in another config turns it off from when that runs | [`goldsrc_dod_quirks.md`](goldsrc_dod_quirks.md), `goldsrc-hooks/src/lightmap_rebuild.rs` |
| `ds_map_fix_forcehltv_models` | `1` | a POV demo played as HLTV (`dem_forcehltv 1`) draws the map's own models (sandbags, banisters, a tank), which the game leaves out there: DoD draws a map's `env_model`s through one temp entity `CClientEnvModel::Think` makes, and the engine never calls the code that calls it in that session. At `1` the hook calls the game's own `Think` while the models have no carrier. Turned on mid-demo they appear on the next frame; turned off, they go at the next map load. `GOLDSRC_HOOKS_ENV_MODELS=0` turns it off for the session. On by default (#2042): it fixes a fault nobody would choose, not a look; a `0` in your config turns it off | [`goldsrc_forcehltv_pov.md`](goldsrc_forcehltv_pov.md), `goldsrc-hooks/src/env_models.rs` |
| `ds_spec_hide_hltv_messages` | `0` | drops the text an HLTV proxy puts on screen during playback ("You're watching HLTV. Visit www.valvesoftware.com", and a proxy operator's own `msg` lines) as it arrives, so an HLTV demo needs no patched copy. Only director text messages: the pipeline's highlight labels and everything that drives the spectator camera still go through. A message already on screen when it's turned on fades out on its own | `goldsrc-hooks/src/hltv_messages.rs` |
| `ds_spec_xray_show` | `0` | x-ray, like CS:GO's GOTV, while a demo plays: `1` draws every living player behind a wall or a solid brush entity (crates, doors, #1603) as a soft silhouette in their team's colour, shaded by the game's own light on them and a little see-through, with no outline, their own shape with nothing pushed out (#1742) (Allies green, Axis red by default; `ds_spec_xray_allies_color`, `ds_spec_xray_axis_color`), only where something hides them, so a player in the open looks as they always do; `2` also gives the players in view a thin outline in their team's colour (#1743). The player the in-eye camera looks out of has none. In an HLTV demo every player on the map shows, past the engine's own PVS cull; a POV demo has only the players the recorder's server sent. The same colour at any distance, so it holds on bright and dark walls; never in a live game (#1297). Not yet behind see-through brush entities such as fences, grates and foliage (#1642), and a player behind another x-rayed player shows through them only some of the time (#1643): [`goldsrc_xray.md`](goldsrc_xray.md), Limits | `goldsrc-hooks/src/spec_xray.rs`, [`goldsrc_xray.md`](goldsrc_xray.md) |
| `ds_spec_xray_allies_color` | `"60 190 60"` | x-ray's colour for the Allies: "R G B", three whole numbers 0-255, the way the game's own `con_color` takes it. Anything else draws the default and says why in the console, once per value typed. Console only: the Settings tab has no colour control | `goldsrc-hooks/src/spec_xray/colour.rs` |
| `ds_spec_xray_axis_color` | `"205 50 50"` | the same for the Axis | same |
| `ds_debug_log_texture_loads` | `0` | logs every HD-eligible texture load: replaced (from which file) or why not | same |
| `ds_debug_keep_detail_cache` | `0` | puts the engine's detail texture cache back, to compare. By default the hook bypasses that cache (#463, #703): `DT_SetRenderState` skips binding a detail texture it thinks is still bound, and nothing ever resets what it remembers, so a run of surfaces can draw with no detail, or another surface's, depending on where the camera stands. Seen on the 25th Anniversary build: the wall left of the double doors leaving harrington's Allied spawn | `goldsrc-hooks/src/detail_cache.rs` |
| `ds_debug_cloak_instead` | `0` | with `ds_capture_stay_behind` on, a minimised game is DWM-cloaked in place (`DWMWA_CLOAK`, from inside the game's process) instead of parked off-screen, and uncloaked when activated, to compare the two (#723). The hook log says whether DWM accepted the cloak; when it refuses, the game is parked as usual | `goldsrc-hooks/src/hlae_window.rs` |
| `ds_demo_seek_skip_between` | `0` | `1` makes `ds_demo_seek_to`/`_by` land without running the director events and console commands they jump over; `0` runs them, as the editor's Goto does | [`goldsrc_viewdemo.md`](goldsrc_viewdemo.md) |
| `ds_demo_fast_load` | `1` | `viewdemo` reads the demo into its world for up to 8 ms of each frame instead of the engine's 33 network packets a frame, so a demo loads faster while it plays on. A number above 1 is the budget in milliseconds (at most 100); `0` is the engine's own 33 packets. A frame always reads at least 33, so loading is never slower than stock. On by default: it changes how fast a demo loads, not what it looks or sounds like (#798, #1740). 8 ms is also the best budget (measured on both builds, #1295): it loads about twice as fast as `0` and holds about 110 fps while loading, while 16 ms and up load barely faster (half a second sooner on a 23-minute demo) and drop to about 57 fps (16), 29 (33) or fewer until the demo has loaded; the Settings tab's choices say so ([`goldsrc_viewdemo.md`](goldsrc_viewdemo.md) §5 has the table). The hook log has one `fast_load:` line per load with its time, packets and frame times; `playdemo` is unaffected. With `0` a review never stops a slow load, only says so; a capture batch still skips it at three minutes (#1994) | `goldsrc-hooks/src/fast_load.rs`, [`goldsrc_viewdemo.md`](goldsrc_viewdemo.md) §5 |
| `ds_demo_forcehltv_now` | `0` | `dem_forcehltv 1` (or `0`) typed while a `viewdemo` demo plays switches that demo there and then, instead of at the next `viewdemo`: the demo loads again as HLTV (or POV), held still on one frame through the load (the game itself un-pauses it part-way, so the hook pauses it again), seeks back to the same time, and gets back its pause and speed; going to HLTV the camera goes in-eye on the recording player (`ds_spec_target <recorder>; spec_mode 4`), checked until it holds. A seek typed during the load (`ds_demo_seek_to`/`_by`) moves where it lands. When the recorder holds the slot `dem_forcehltv` gives the viewer, the demo has no HLTV view of them and the camera is left as it is. The game reads `dem_forcehltv` only when a demo loads, and everything the client knows about being HLTV comes with that load, so the switch is a reload, not a flag flip ([`goldsrc_forcehltv_pov.md`](goldsrc_forcehltv_pov.md)). Nothing happens for the value the demo already has, an HLTV demo (it plays as HLTV either way), `playdemo`, or while a review or a capture batch runs (the value then waits for the next `viewdemo`, as stock). Off by default: a reload takes 10 s or more, and typing `dem_forcehltv 1` only to set up the next `viewdemo` would start one nobody wanted | `goldsrc-hooks/src/forcehltv_now.rs` |
| `ds_ui_demo_list_folders` | `1` | the Load Demo window, and the DoD Studio window's Demos tab, also list folders and open them, so demos in subfolders or outside `dod/` can be picked; a row is the demo's path from `dod/`. The Load Demo window lists `../` to go up; the Demos tab has an Up button instead. in the Load Demo window `dod/` also lists each drive (`D:/`), whose folders come straight from the disk and whose demo rows are full paths (`viewdemo` takes them with `ds_demo_other_drives`); the Demos tab has Back, Forward and Up, a Go to dropdown (game folder, Studio's analysed demos: every demo in the analyzer cache as one list, This PC: every drive as one list, which Up opens from a drive and greys out on, drives, Studio's demo folders, folders visited lately), remembers its folder between sessions, and shows an icon per row (up, folder, drive, POV demo, HLTV demo) in a first column (#779). A demo whose path has a `;` is not listed in the Load Demo window (Studio's analysed demos included): the movie builds cut the load line at the `;` and would open a file that is not there, and the 2017 build would run the rest as a second command, so it refuses the row; the Demos tab lists and loads it (#2148) | `goldsrc-hooks/src/demo_list_folders.rs`, #408 |
| `ds_ui_demo_list_hide_empty` | `0` | while folders are listed and counted (`ds_ui_demo_list_show_counts 1`), a folder with no demo anywhere inside it (any depth) is left out | `goldsrc-hooks/src/demo_list_folders.rs` |
| `ds_ui_demo_list_count_subfolders` | `0` | a folder row's demo count on the Demos tab includes its subfolders (the Settings tab's "Counts include subfolders"); `0` counts only the demos directly in it, and a folder with none there but some deeper reads "0 here, 12 inside" (Hide empty folders keeps it, since empty means none at any depth). Counted off the game thread, with a progress bar on the Demos tab; the hook log says how long each count took (`folder_counts:`) | same |
| `ds_ui_demo_list_show_counts` | `0` (counting every folder slows the window on a big library) | folders are counted in the background, and folder rows on the Demos tab end in "(N demos)" (the game's own Load Demo window shows no counts either way). `0` counts nothing at all, so a folder opens with no progress bar and no second fill; `ds_ui_demo_list_hide_empty` and `_count_subfolders` need the counts, so they do nothing then and their Settings boxes hide | same, #787 |
| `ds_demo_other_drives` | `1` | `viewdemo` and `playdemo` open a demo on another drive by its full path, as in `viewdemo "D:/folder/demo"`. The first time a drive is named its root (`D:\`) is added as a search path, last and under the hook's own path ID, and the rest of the path is opened under it; the game's own files are never looked for there. `0` leaves such a name to the game, which does not find it (the Anniversary file system asserts on the `:` and closes the game) | `goldsrc-hooks/src/demo_other_drives.rs`, #776 |
| `ds_demo_show_load_progress` | `1` | while `viewdemo` is still reading a demo, the stock VCR bar shows a percent and a progress bar where its time label sits (the buffered span over the demo's own playback length, the DoD Studio window's number), hidden again once the console says "Demo file completely loaded.". Only on the bar layout DoD Studio's launch writes to `dod_addon\resource\DemoPlayerDialog.res` (`native/src/demo_bar_res.rs`, from the user's own `dod\resource` one or the stock `valve` one, never written back), so a game started without `-addons` or without Studio shows nothing; does nothing while `ds_ui_viewdemo_in_panel` is on, since that window shows it then | `goldsrc-hooks/src/demo_bar_progress.rs`, #465 |
| `ds_ui_viewdemo_in_panel` | `1` | `viewdemo` opens the DoD Studio window (`ds_ui_panel`), whose playback controls take the VCR bar's buttons, time slider and time label; the stock bar stays off screen while this is on, with the window open or closed (ESC → DoD Studio opens the window again); `0` brings the stock bar back | `goldsrc-hooks/src/studio_panel/panel_toggles.rs`, #408 |
| `ds_ui_console_in_panel` | `1` | the console key (`toggleconsole`) opens the DoD Studio window, whose console is the real one's history, input line and Submit button; the key with the window on screen, whatever tab it is on, goes back to the game and leaves the window open for the next ESC (at the main menu, with no game to go back to, it goes to the input line) | `goldsrc-hooks/src/studio_panel/panel_toggles.rs`, #408 |
| `ds_ui_resizable_windows` | `1` | every GameUI window (VCR bar, events list, Load Demo, Options...) can be resized by its edges, like the console; its controls stretch as far as their `.res` `autoResize`/`pinCorner` allow. `0` puts back the ones it changed | `goldsrc-hooks/src/window_layout.rs`, #408 |
| `ds_ui_remember_layout` | `1` | each GameUI window comes back where it was left, and at its size when resizable, after the game restarts; kept in `%APPDATA%\dod-studio\goldsrc_hooks_windows.txt` | same |
| `ds_ui_review_keys` | `1` | Review highlights answers on the game screen: while a highlight plays and at its end, where the review pauses, a box lists Y Yes, M Maybe, N No, R Replay, B Back, Space Next (on without answering), S Stop: one key for each of the Review tab's buttons, in their order. An answer while the highlight plays ends it and moves on (#1141). For 1 s after each highlight starts playing Y, M, N, R, B, Space, PgUp and PgDn are greyed and do nothing, so a double press can't answer the next one unseen; X, Up/Down, S and E work through it (#1744). E opens a small form over the demo for the kill range and note (#1139; Tab between boxes, Enter saves, Esc cancels; the answer keys do nothing while it shows), X turns X-ray (`ds_spec_xray_show`) off, or back on at the value it last had, and the box says which, Up and Down play the highlight one step faster or slower through the VCR bar's speeds (0.25x, 0.5x, 1x, 2x, 4x, #1437; the box says the speed when it isn't 1x; a speed chosen this way wins over the fast-forward over gaps until the highlight ends, and every highlight starts at 1x; `ds_demo_review faster` and `slower` do the same from any bind), PgDn and PgUp go to the first highlight of the next or previous demo, leaving the ones skipped unanswered and counted as left to answer (#1601; greyed in a review of one demo and, like Back and Next, for the first second; `ds_demo_review next demo` and `back demo` from any bind), and ESC still opens the DoD Studio window's Review tab. The keys work only during a review highlight and while keys go to the game: never while typing in the console, chat or a window's box, and at any other time each key does what it always does. They take no bind, so `config.cfg` is untouched. Each letter is the key that says it, wherever the keyboard has it (Y on a German one, M on a French one), and on a keyboard with Greek or Cyrillic letters the box shows those (#1799). `0` opens the Review tab at each highlight's end instead (#660) | `goldsrc-hooks/src/review_keys.rs` |
| `ds_ui_review_info` | `1` | Review highlights: while a highlight loads and plays, a box on the game screen says where it is, with the answer keys: `Demo 3 of 10, highlight 2 of 5` (the demo's place among the review's demos and the highlight's place in its demo; `Highlight 2 of 5` in a review of one demo; the kill count is left to the kill range line, #1601), and under it `215 of 3,241 overall, 3,026 left to answer` (only what is left in a review of one demo; #1583), in the same two colours (#1601). The Review tab's heading says the same on one line, with `left` where the box says `left to answer` (`29,043 left`). Under that it says the player (`Player: m00cat`: the highlight's player as the scan named it, the recorder of a POV demo, the one the camera follows in an HLTV demo; #1601 names it in POV demos too), the demo's file name (`Demo: dod_anzio.dem`, cut short with `...` past 60 characters, #1601), the kill range (`Kills 2-3`), with the range the scan found in grey beside it when the range was changed (`(was 1-4)`), and how long the range lasts, as its card in Highlight Details says it and from the same kill times (`| Duration 4.2 s`; none for one kill; it follows the range E's form sets, #1601), and the whole note, wrapped onto up to four lines and cut short with `...` after that (#1399, #1437; display only: E's form or the Review tab changes them). These header lines have their labels in orange and their values in white, and the answer in green (yes), yellow (maybe) or red (no). While it plays the box lists its kills (time, victim, weapon), the next one to come in amber behind a `>` (#1140), under the demo player's clock now (`Now 5:41`, the kills' clock, and `Speed 2x` beside it when the demo doesn't play at 1x). The answer keys' box shows at a highlight's end either way (#660); with this off the keys still answer while a highlight plays, unseen | `goldsrc-hooks/src/review_keys.rs` |
| `ds_ui_show_problems` | `0` | `1`: what the DoD Studio window's Problems tab lists also shows on the game screen for 8 s as it happens, never in an HLAE or batch capture. The tab lists it either way (`ds_ui_panel`). One line each under the spectator view's top bar, newest on top, three at most, a repeat counted (`x3`), fading at the end; a long one is cut and the tab has all of it. **Never in an HLAE or batch capture:** the hook draws the lines itself each frame, and draws none while a capture batch or Watch in Game runs (from its start to 10 s after its end, since OBS records a little past its clips), while HLAE records, by a batch, a key or a typed `mirv_recordmovie_start`, or while `host_framerate` is set; what came up meanwhile shows afterwards, and Studio's activity log and Capture page list it during a batch. A recorder the player starts themselves (OBS or the NVIDIA app by its own hotkey) can't be seen from the game: keep it `0` to record that way. Nothing is shown either without HLAE's recording commands or the game's `echo` to watch (`GOLDSRC_HOOKS_EVENTS=0`), since a capture could then go unseen; `ds_debug_status` says what holds the lines back and how many wait | `goldsrc-hooks/src/notice.rs`, `capturing.rs`, #1602 |

The HD rows work the same on the pre-Anniversary and the 25th Anniversary
`hw.dll` (#370).

## Commands

Always a command rather than a cvar when it has subcommands or a variable
argument count, which a cvar's single value can't hold.

**Never in a recording.** The engine writes the name of a command that a
client DLL added into a demo being recorded in live play, and playback runs it
again. The hook takes its own commands out of that (`cmd_list.rs`, #1878), so
no demo holds a `ds_` command. The game's own client commands are still
recorded, as without the hook, and so are HLAE's `mirv_` commands, by name
only: `mirv_fov 90` is stored as `mirv_fov`, without its value (seen on both
engine builds, 2026-12-24).

**Named parameters.** A command (or subcommand) that takes more than three
values, or any optional ones, names its parameters: each value follows its
name (`killer 3`, `at 7:42`, `id <player> in <demo> to <name>`), and the
named parts can come in any order. A row of positional values would need
`-` placeholders for the ones left out, and nobody remembers which slot is
which (#1021). Short commands with a fixed shape stay positional
(`scale 2`, `block <id>...`, `fake <killer> <victim> <weapon>`). A value
with spaces goes in quotes; GoldSrc's console can't put `"` or `;` inside
one. An unknown name is refused, and the message names it, so a typo never
silently does something else.

### `ds_debug_status`

No arguments. Always reports the four suppression cvars, the two
`debug_log_*` cvars and `ds_hud_deathmsg`'s own status; the rest
(including the animation fix and gunshots fix) are only included while
enabled, since a flag being on says nothing about whether
their preconditions are currently being met and they'd otherwise be noise
when off. Force-calls the per-frame `poll()` first, so chaining a cvar set
and a status query on one `;`-joined console line reports the post-change
state, not the state from before that line ran.

It also shows a `demo player:` line read from DemoPlayer.dll: the demo's
clock, its start and end, `paused` or `playing` (and `loading`) and the
speed, or `no demo`, so Watch in Game's pause at a clip's end (#2113) can be
read here. The `done:` line a hook-run batch writes when it finishes ends
with `, clock <seconds>`, the demo clock it stopped at.

### `ds_hud_deathmsg`

Raises DoD's four-line cap on the kill feed, moves it, hides frags, injects
one by hand, changes the names' font, or scales the weapon icons. It also
changes or hides one recorded kill (`replace`, #1021), and empties the feed
now, at a new round or when the watched player dies (`clear`). The font
(#562), the scale (#728), the layout (#1022) and the gap take effect on the next frame.
HLAE's own
`mirv_deathmsg` supports only
`cstrike` and `tfc`, so none of it works for DoD. See
[`goldsrc_death_notices.md`](goldsrc_death_notices.md).

| subcommand | does |
| --- | --- |
| `ds_hud_deathmsg` | status + usage |
| `ds_hud_deathmsg max <4..127>` | lines of kill feed shown at once (default 4). The first time you go above 4 in a game, the feed on screen empties until new kills come, since the lines are then kept in a longer list; back at 4 the game's own list shows again, and above 4 once more the longer list as you left it, less the lines whose time ran out |
| `ds_hud_deathmsg offset <-4096..4096>` | y the feed starts at (default 20); negative pulls it above the top of the screen |
| `ds_hud_deathmsg offset default` | hand y back to the default layout: the game's, or with `ds_spec_hud_below_bar 1`, while spectating, just below the spectator bar (at the top while it's hidden, under the minimap while `_cl_minimap 2` shows it) |
| `ds_hud_deathmsg block <id>...` | hide frags involving these players (replaces the set) |
| `ds_hud_deathmsg block !<id>...` | hide everything *except* these players |
| `ds_hud_deathmsg block clear` | stop hiding anything |
| `ds_hud_deathmsg players` | list each player's slot, name and SteamID as `block` sees them (0 = the engine gave none) |
| `ds_hud_deathmsg fake <killer> <victim> <weapon>` | inject one by hand; weapon is a name (`d_garand`, `garand`) or `1..43` |
| `ds_hud_deathmsg replace [killer <id>] [victim <id>] [at <time>] [in <demo>[,<demo>...]] with [killer <id>] [victim <id>] [weapon <weapon>]` | change one kill-feed line as it arrives (see below) |
| `ds_hud_deathmsg replace ... with hide` | hide just that line |
| `ds_hud_deathmsg replace list` / `remove <n>` / `clear` | list the lines (numbered), drop one, or drop them all |
| `ds_hud_deathmsg font <face> <size> [bold] [shadow]` | draw the names in that Windows font, `size` 4..200 px, from the next frame on (no reload); the face can be unquoted (`font Times New Roman 24`); the line step grows with the font (`scale` sizes the icon); each name keeps its team colour. Past Latin-1 the face draws the characters it has (Bahnschrift: accented Latin, Cyrillic, Greek, `™`, `€`) and Tahoma the rest, as the game would; a missing one with a plain form is written that way instead (`⅞` as `7/8`) and stays in the face. The `outline` flag is accepted but this engine's font renderer has none: use the `outline` subcommand |
| `ds_hud_deathmsg font default` | the game's own font again (`EngineFont` in `TrackerScheme.res`) |
| `ds_hud_deathmsg fallback <face> [<face> ...]` | up to 4 Windows faces to try, in order, for a character the `font` lacks, before Tahoma (e.g. `fallback "Segoe UI" Tahoma` beside `font Bahnschrift SemiBold 32 shadow`); each at the font's size, weight and shadow, and the names still measure right. One argument per face, so quote a face with a space in it; a face Windows doesn't have is left out with a note. A character with a plain form still keeps it (`⅞` as `7/8` in the font itself). Kept across `font` changes and `font default`; applies to a `font` only, not the game's own |
| `ds_hud_deathmsg fallback default` | no backup faces: Tahoma only, as the game does (the default) |
| `ds_hud_deathmsg scale <1..8>` | draw the weapon icons that many times their size (`1.5`, `2`, `3`), from the next frame on; the lines are spaced and right-aligned to match (with `scale`, `font`, `outline` or `background` in force they keep 1/160 of the screen's width clear of the right edge, or a quarter of the text's height when that is more, so a big last letter or a drop shadow is not cut), the names are centred on the line beside a taller icon, and an icon is centred on its line when the `font` is taller than it. It is the same sprite magnified (bilinear, alpha-tested), so HD HUD sprites (#728 (a)) are what make it sharp |
| `ds_hud_deathmsg scale default` | the game's own size again (`scale 1` is the same) |
| `ds_hud_deathmsg layout even` | every weapon icon in a box 26 rows tall (times `scale`), from the next frame on: every long gun's barrel on one line and its full magazine and bipod shown (a gun that doesn't fit is drawn smaller, its barrel kept on the line), pistols and launchers at their own size on that line, knives and grenades centred, so every line steps the same and the names are centred on it; each box is only as wide as its icon's art, so the names sit as close to a stick grenade as to a rifle (`gap` sets that space). It draws from DoD Studio's own atlas for the HD style in use (`sprites\dodstudio_killfeed_<style>.spr` in `dod_addon`, built by `killfeed_icons.py --even`; `dodstudio_killfeed_overrides.spr` wins over every style, and the shared `dodstudio_killfeed.spr` older builds wrote is the fallback; a `ds_hd_style` change loads the new style's atlas, #2086; an atlas whose HD frames the session can't see, built while the game was open or its frames deleted, is passed over for the next, with a line in the hook log and a warning in Studio (built while the game was open: it shows after a restart; frames deleted: build or freeze it again); `ds_map_hide_asset add sprites/dodstudio_killfeed.spr` hides the even icons whatever atlas draws them) and only while HD is on (`ds_hd_enabled 1`) and that atlas went up with its HD files; otherwise it says why in the status and the game's layout stays. Why goes to Studio too (a `KILLFEED_LAYOUT` line on the events pipe, once per change and again at each batch's start), which writes it to the activity log and warns under the capture status line while a batch runs (#1339). Works at `scale 1` with no `font` too |
| `ds_hud_deathmsg layout default` | the game's own boxes and spacing, with whatever icons the sheets hold (the default) |
| `ds_hud_deathmsg gap <0..64>` | with `layout even`: that many screen px (not scaled by `scale`) between each name and the icon's art, on both sides, from the next frame on. Counted from the name's `outline` when one is drawn, and on the killer's side from the `font`'s `shadow` (1 px), so the visible space stays the same with them on; the names' own side bearings (a px or two per glyph) stay as the font draws them. The atlas's boxes are trimmed to each icon's art (atlas v2, `killfeed_icons.py --even`), so it is the same for a stick grenade as for a rifle; an atlas built before keeps each icon's empty columns |
| `ds_hud_deathmsg gap default` | the game's spacing: 5 px between the killer's name and the icon, none between the icon and the victim's name (the default); with the trimmed atlas that is how far every icon now sits, as a rifle always did |
| `ds_hud_deathmsg outline <0..4> [colour] [alpha]` | outline every name that many px (default black, alpha 255), drawn as the name repeated around itself before the coloured pass; works with the game's font (always opaque there: the engine's text call takes no alpha) and with `font`. `0` is off |
| `ds_hud_deathmsg outline default` | no outline (the default) |
| `ds_hud_deathmsg background <alpha> [colour] [padding]` | one translucent box behind each line, from the killer's name to the victim's, `alpha` 0..255, colour default black, `padding` 0..64 px sideways (default 4); the box is the line's height, 2 px short. A name taller than its icon makes the box taller than the step to the next line, so on rifles' lines the boxes overlap: 23 px on a 16 px step in the engine's font at 1440p |
| `ds_hud_deathmsg background team <alpha> [padding]` | a box behind each name instead, in a dark shade (a quarter) of that name's team colour; the icon gets none |
| `ds_hud_deathmsg background allies <colour>` / `background axis <colour>` | that team's box colour for `background team` (`allies` covers the British, who are team 1 on a British map); `background allies default` goes back to the shade |
| `ds_hud_deathmsg background default` | no boxes (the default), and `allies`/`axis` back to the shade |
| `ds_hud_deathmsg clear` | empty the kill feed now (each line goes on the next frame, the way an expired one does); works in Scheduled Commands at a tick |
| `ds_hud_deathmsg clear_on restart <0\|1> [delay]` | at every new round, `delay` seconds later (default 0, up to 600), clear the lines that were up when it restarted; lines that arrive during the delay stay (see below) |
| `ds_hud_deathmsg clear_on death <0\|1> [delay]` | when the player the view belongs to dies (a POV demo's recorder, or the player an HLTV demo watches in eye), `delay` seconds later, clear the lines up at the death, that death's own line included; later lines stay |
| `ds_hud_deathmsg clear_on default` | neither (the default) |

`clear_on restart` follows DoD's `RoundState` reset, the message that starts
every round. In 176 WSOD25 demos (POV and HLTV) it came 3 s after every round
win (5 s on some servers), when a clan match went live (both teams ready, then
the 10 s count), at the start of a recording, and every 20 s while a server
said there were not enough players. A half that ends on the map's time limit
sends none: the map changes, and the next demo starts with an empty feed. A
single flag capture sends none either, and a full cap's own lines stay up
through the win: they go at the restart.

A `colour` for `outline` and `background` is three numbers `r g b`, each 0..255 (`10 40 110`), or one hex colour: `#0a286e`, the short `#0af` (each digit doubled, so `#00aaff`), or six digits without the `#` (`0a286e`). Three digits need their `#`, since `255` on its own is a number. The `#` works from the console and from a cfg line alike, e.g. `ds_hud_deathmsg background allies #0a286e`.

A `block` id is any of:

- **A slot number**, as before. It only holds for one demo, because the same
  player gets a different slot in every demo.
- **A SteamID**: the 17-digit SteamID64 (`76561197975574370`),
  `STEAM_0:0:7654321`, or SteamID3 `[U:1:15308642]`. Paste it as is: the
  console splits it at each `:`, and the hook joins it back. It is matched
  against each player's userinfo `*sid` at every death notice, so one command
  works across a whole batch of demos and survives reconnects.
  `ds_hud_deathmsg players` lists every player's slot and SteamID.
- **`self`**: the recording player in a POV demo. An HLTV demo has no
  recording player, so there `self` matches nobody, and the console says so
  once.

Mix them freely. `ds_hud_deathmsg block !self !76561197975574370` shows
only your own frags in both kinds of demo: in a POV demo both entries point
at you, and in an HLTV demo `self` drops out and the SteamID finds you.

#### `replace`: change or hide one kill (#1021)

`replace` rewrites a recorded kill's line in the kill feed: who got it, who
died, or the weapon. The motivating case is a kill the recorder stole from a
teammate, shown as the teammate's:

    ds_hud_deathmsg replace killer self victim STEAM_0:0:5550001 at 7:42 in dice-wsod25_r03 with killer STEAM_0:1:5550002

- **Before `with`: which kill.** `killer` and `victim` take an id as `block`
  does (a slot, a SteamID in any form, or `self`); at least one of them is
  needed, so a slip can't change every kill. `at` is the demo bar's clock
  (the one `ds_demo_seek_to` takes), as `m:ss`, `h:mm:ss` or seconds, and
  matches within 2 s. `in` takes a demo file name, a comma list, or `*`
  patterns (`wsod25_r03_*`), compared with the loaded demo's file name
  without its folder or `.dem`; without `in` the line applies to every demo.
  A part left out matches any.
- **After `with`: what changes.** `killer <id>`, `victim <id>`, `weapon
  <weapon>` (the names `fake` takes, or `1..43`); a part left out stays as
  recorded. Or `hide` alone, which hides just that line. The names' colours
  follow the new killer's and victim's teams.
- **Named, any order**, per the rule above.
- **Refused, with the reason:** no `killer` or `victim` before `with`;
  nothing after `with`; no `with`; a word given twice; an unknown word,
  named in the message.
- **Warned, not refused:** `self` or a slot without `in`, since each is a
  different player in each demo ("self is a different player in each POV
  demo; add `in <demo>` or use a SteamID").
- **The kill feed only**, and the console's kill line with it. The
  scoreboard's frags, the POV effects (red screen, kill sound) and the demo
  file are untouched. A new killer or victim has to be in the demo; when
  they aren't, the line shows as recorded and the console says so once.
- The first line that matches a kill decides. `block` then filters the
  feed as `replace` left it. `fake` lines are not changed. The same line
  sent twice (a batch's Initial Commands run again for every demo) is kept
  once.
- A kill played again after a seek matches again. During a stepped forward
  seek the world clock runs up to one 5 s step ahead of the kills being
  read, so the match then allows that whole step. Under `playdemo`, which
  has no demo bar, `at` uses the client's clock instead (not measured).

### Hiding HUD parts with the game's own cvars

`ds_hud_hide_element <name> <0|1>` hid one HUD element by name until #342
retired it. Where the game already has a cvar that does the job, use that;
DoD Studio adds a `ds_` setting only for what no stock cvar reaches.

| what | how to hide it |
| --- | --- |
| chat | `hud_saytext_internal 0`: the chat element draws nothing while it is 0, exactly what `ds_hud_hide_element saytext 1` did. The `hud_saytext` command toggles it. Not saved to `config.cfg` |
| objective icons and capture bars, the objective timer, the reinforcement clock | `cl_hud_objectives 0`, `cl_hud_objtimer 0`, `cl_hud_reinforcements 0` (one each; the reinforcement clock never shows while spectating). "Warmup Mode" is `ds_hud_hide_clan_text`'s |
| the kill feed | `hud_deathnotice_time 0`: each new kill expires as it arrives; a line already up stays until its own time runs out. `ds_hud_deathmsg block` hides chosen players' kills. `hud_draw 0` hides the whole HUD (not the scoreboard, the spectator bars or the command menu) |
| HUD icons: MG deploy, blood, bandage, the marker arrow | `ds_map_hide_asset add icon_mg_deploy` (`icon_blood`, `icon_bandage`, `hud_mapmarker`); the TNT icon is `sprites/tnt.spr`, and a map's capture-area icon is the sprite its `dod_capture_area` names (`ds_map_hide_asset list` shows the sheets drawn so far) |
| the teammate name and health under the crosshair | `ds_hud_hide_teammate_info 1` |
| HUD messages | `ds_hud_hide_map_text`, `ds_hud_hide_plugin_text`, `ds_hud_hide_clan_text`, `ds_spec_hide_text`, `ds_spec_hide_hltv_messages` |
| text menus | `ds_hud_hide_command_menus` (the voice-command menus, and the command menu), `ds_hud_hide_plugin_text` (every other menu: plugin menus and votes) |
| the auto-help hint box | `ds_hud_hints_follow_ah 1` with `_ah 0` (the game saves `_ah` and sends it to servers, so live hints go off too) |
| centre text | `ds_hud_hide_center_text`; the camera mode name is `ds_spec_hide_text`'s, the MG "Deploy... to Reload!" prompt `ds_hud_hide_mg_hint`'s |
| tram controls | nothing: no map in use has trams |

The `cl_hud_*` cvars and `hud_deathnotice_time` are saved: the game writes
them to `config.cfg` when it quits (unless the file is read-only), so a value
set for a capture carries into live play, one that Studio's Initial Commands
set included. Set them back afterwards.
`hud_saytext_internal` and the `ds_` settings are never saved. See
[`goldsrc_hud_elements.md`](goldsrc_hud_elements.md).

### `ds_map_clear_decals`

No arguments. Empties the engine's 4096-slot decal pool on command,
unlinking each decal from its surface first the way the engine's own remove
functions do. Nothing to do with `r_decals`. Works on the pre-Anniversary
and the 25th Anniversary `hw.dll`.
See [`goldsrc_decals.md`](goldsrc_decals.md).

### `ds_map_reload_lighting`

No arguments. Reads the loaded map's `dodstudio_maps\<map>_light.txt` again
and applies it from the next frame: the old change is put back first, so a
new scale replaces the old one instead of multiplying it. For trying values
while a demo plays, paused or not. The console prints what changed (boxes,
lights, luxels and surfaces) or that nothing did; skipped lines go to the hook
log. Needs `ds_map_apply_lighting 1`. `goldsrc-hooks/src/map_light.rs`.

### `ds_demo_seek_to` / `ds_demo_seek_by`

`ds_demo_seek_to <time>` jumps `viewdemo` playback to a world time (the
clock the editor's events list shows); `ds_demo_seek_by <time>` jumps
from where playback is, back when negative. The time is seconds (`610`,
`610.5`), `m:ss` (`10:10`) or `h:mm:ss` (`1:02:03`), quoted or not, with a
minus for going back (`ds_demo_seek_by -0:30`); anything else is refused with
a line saying which forms it takes (#928). Neither pauses, and both refuse
under `playdemo`. Pre-Anniversary and 25th Anniversary `DemoPlayer.dll`.

While the demo is still loading, a seek typed on the same line as the
`viewdemo` (`viewdemo mydemo; ds_demo_seek_to 10:05`) waits:
`will seek to 10:05 once the demo has loaded`, then
`the demo has loaded; seeking to 10:05` when it runs. Only the last one
counts, and anything done to the demo first cancels it, with
`cancelled the seek to 10:05 (you <did what>)`: another seek, pausing, a
speed change, moving the clock (a demo-bar click or drag), or loading or
closing a demo. A seek typed later while the demo is still loading is
refused, as before.

A forward jump of more than 5 seconds moves 5 seconds per frame until it lands
(#596), so the names, teams and scores of everything jumped over reach the
game; a 20-minute jump takes a few hundred frames. The console commands it
replays (a POV demo's key presses) are dropped and the keys let go on landing,
since the engine would run them one a frame long after it (#702). A jump
back starts over and steps forward the same way (#830, #1085), from the
demo's first recorded frame, so flags, scores and zoom are right where it
lands; it takes a second or two. Either way the kill feed is emptied one
`hud_deathnotice_time` before the landing, and the kills replayed after that
are given the time left that playing in would leave them, so the feed shows
what playing in would. A `ds_demo_seek_by` typed while a jump is still stepping counts from
where that jump is heading: -10 pressed twice goes back 20 s. Anything after the time is
a command to run once the jump has landed:
`ds_demo_seek_to 1335.3 ds_spec_target 13`; quote a line of several
commands so the console keeps its `;` for later:
`ds_demo_seek_to 1335.3 "spec_mode 4; ds_spec_target 13"`. The in-game
Highlights tab's Go uses that. See [`goldsrc_viewdemo.md`](goldsrc_viewdemo.md).

### `ds_demo_reload`

No arguments. Plays the last demo started with `playdemo` or `viewdemo`
again, from the start, by running the same command with the same name. Says
so when no demo has been played this session. See `src/demo_reload.rs`.

### `ds_capture_schedule`

R&D for #434 (the hook runs a batch's commands instead of frames patched into
the demo). `load "<file>"` reads a schedule: `dodstudio-schedule 1` on the
first line, then `<seconds>`, a tab and a command per line, the seconds on the
demo player's clock (the one `ds_demo_seek_to` takes). While a `viewdemo`
demo plays, each command runs once through the engine's `pfnClientCmd`, on
the first frame at or past its time; a seek back re-arms the commands after
it, and a jump forward runs the ones it passed, late. The hook log has each
command's due time and how late it ran, and, while a schedule is loaded, every
`[dod-studio]` marker `echo`ed from any route on the same clock. `clear` drops
the schedule; bare says how far it got. Commands run this way skip the demo
command filter (#679). Source: `goldsrc-hooks/src/schedule.rs`.

### `ds_capture_batch`

Studio's **Seek Between Clips** (#434): runs a capture batch on the original
demos instead of patched copies. `start "<file>"` reads the batch file Studio
wrote (`native::patch::runtime_batch`): `dodstudio-batch 1`, then per demo a
`demo <path>` line, its `init` commands, and `at <seconds> <command>`,
`seek <seconds> <to>` and `next <seconds>` lines on the demo player's clock,
and `end` commands after the last demo, all tab-separated. A
`back <seconds> <to>` line ends a pass through the demo and goes back to `to`
(the rewind above) for the next pass, such as a clip's variant (#1085). A
`//check <size>:<modified>` line after a `demo` line is that file's size and
modified time (nanoseconds since 1970) as Studio last saw it: a demo that no
longer matches on its turn is skipped as below, not played (#1978). The time
matches within 2 seconds, or a whole number of quarter hours off, as a clock
change moves it on a FAT32 drive. The line is a comment to a hook DLL older
than it, which plays every demo unchecked. Each demo is loaded with
`viewdemo`; once it has loaded, the init commands run, then each timed line
runs once on the first frame at or past its time, and where the patched demo
fast-forwarded the batch seeks (the stepped seek, #601). Nothing runs while a
seek is on its way. A demo that doesn't load in three minutes, stops, ends
early, or is another file than Studio checked is skipped with a
`BATCH_PROBLEM` line on the events pipe, which Studio writes to the activity
log and shows under the Capture page's
status line and on each of the demo's clips in Last Batch (#2025; while
Studio is watching the batch: one that ran on without Studio shows them as
Missing, and the reason is in the game's console log and the hook's log); one
that doesn't load in three minutes has its load stopped first (`disconnect`),
so it doesn't read on under the next demo (#1994); one never seen loading is
skipped with nothing to stop. With `ds_demo_fast_load 0` the skip line names
that setting as the likely cause instead of a cloud drive (and on a game
build the fast-load patch does not fit, says fast loading isn't available); the batch still
stops the load, unlike a review, since a longer wait would run into Studio's
own watchdogs, which end the whole batch.
With `ds_view_hide_screen_shake 1`, a POV demo's timed lines wait until its
recorded frames are read (about a second, 10 s at most), the demo paused on
one frame meanwhile, so a shake in the first clip is drawn the same way in every capture of it (#1765).
`hold` makes the batch stop at the next clip boundary (a seek to the next
clip, or the move to the next demo, both after the clip's recording stopped)
with the demo paused and a `BATCH_HELD` line on the events pipe; `go` lets it
go on (`BATCH_GOING`). Studio's Render While Capturing sends them while
renders free space for the next clip (#861). A held batch repeats
`BATCH_HELD` every 5 s; when Studio has been gone from the events pipe for
10 s, the batch ends there, keeping its clips, and the game quits as after a
batch Studio stopped watching.
In OBS mode Studio puts an `at` line running `ds_capture_batch wait_for_recording`
at each clip's `AUDIO_SYNC`: the batch pauses the demo there with a
`BATCH_WAITING_FOR_RECORDING` line on the events pipe, and plays on when
Studio sends `recording` once OBS has started (#1109). With no `recording`
after 20 s it plays on anyway; with Studio gone from the events pipe for
10 s it ends the batch as the space hold does.
Whenever a clip's recording stops, in this batch or a patched demo's, the
hook sends one `CLIP_SUMMARY` line on the events pipe (and writes it to its
own log): the clip's number, its demo time at record start and stop (left
out for a patched demo, whose `playdemo` doesn't run the demo player's clock;
Studio then measures the take by its frames, #2227), the
frames HLAE wrote to its take and which of its markers arrived; a clip cut
short (a skipped demo, `stop`, Studio gone from a held batch) gets one
without its stop. Studio writes
it to the activity log as one line per clip (#1221; `goldsrc-hooks/src/clip_log.rs`),
and judges each clip's take by it: no start, no stop or 0 frames is a failed
clip, and one shorter than planned is flagged (#1401).
`stop` ends the batch; bare says where it is. With
`ds_capture_stay_behind` on when it starts, the game steps aside behind
the other windows (minimised if it had the foreground, which then parks it
off-screen, #723); `away` does that on its own, and Studio sends it the
moment the game takes commands, before the batch starts, unless Keep the
Game Behind Your Windows is off (then it sends `ds_capture_stay_behind 0`). Source: `goldsrc-hooks/src/batch.rs`.

### `ds_demo_review`

DoD Studio's **Review highlights** (#623): plays each queued highlight at
normal speed, from 4 s before its first kill to 2 s after its last, and
pauses for an answer: from the answer keys on the game screen
(`ds_ui_review_keys`, #660; they answer while it plays too, #1141), or, with
those off, on the window's Review tab, which it opens. When the queue's header asks for it
(`gap=` and `speed=`, #665), a stretch between two kills further apart than
`gap` seconds plays at `speed`. The header's `check=<size>:<modified>:<path>`,
one per demo, is that file as Studio last saw it: a demo to load that no longer
matches, as in `ds_capture_batch`, isn't played, the Review tab says why, and
`next` goes to the next demo's first highlight, `back` to the last one before
this demo (#1978).
`start "<queue file>"` begins (Studio
sends it over the game's pipe); `yes`, `maybe` (#661: look again later) and
`no` answer with the Review tab's kill range and note and move on; `replay`, `next` (skip without answering),
`back` and `stop` move around; `next demo` and `back demo` go to the first
highlight of the next or previous demo, as PgDn and PgUp do, leaving the ones
skipped unanswered (#1601); `faster` and `slower` play the highlight one
step faster or slower, as Up and Down do (#1437). `range <from> <to>` and `note <text>` set the
answer from the console, for key binds. `form` opens the kill range and note
form over the demo, as **E** does during a highlight (#1139): a small window of
its own with the menu closed (`ReviewForm.res`); Tab moves between its boxes,
Enter saves (a `[dod-studio] REVIEW_EDIT` line: Studio sets the row's kill
range and note and leaves its mark), Esc cancels, and it closes by itself when
the review moves on, a demo load ends its clip (without saving) or the menu
comes up. Its boxes and buttons take clicks on both builds, and the keyboard
does everything too. Bare prints where the review is.
A demo still loading after a minute gets "Loading slowly: is the demo on a
cloud drive?" on the box and the Review tab (#1993: such a demo loads about
25 times slower in the game). One not loaded in three minutes ends the review
(#1994): the load is stopped (`disconnect`, back to the menu), Studio gets a
`[dod-studio] REVIEW_END` line with `load_timeout` and the demo's path, and
the Review tab says to copy the demo to a local disk. A load that stops by
itself only fails its highlight, which `next` skips, and so does a demo never
seen loading in those three minutes (`viewdemo` could not open it: the file
gone or moved), with nothing to stop; such a demo gets no slow-load line.
When the hook cannot read the game's demo player at all, the highlight's
line says that instead of blaming the file.
With `ds_demo_fast_load 0` (the engine's own load pace, which takes minutes
for a long demo even from a local disk) a review never stops a load: after a
minute the box, the Review tab and the console say it is loading slowly and
name `ds_demo_fast_load 0` as the cause, and the review waits for it however
long it takes. The same goes for a game whose `Core.dll` the fast-load patch
does not fit: the lines say fast loading isn't available on that build.
Turning fast loading on during such a load gives it three minutes from then,
so following the slow line's advice never ends the review at once. A stuck
load still ends with `stop` (or the Review tab's Stop).
With no review running, `ask start` and `ask here` (the Review tab's **From
the start** and **From here**, #1142) ask DoD Studio, over its game pipe, to
review the demo playing: every highlight, from the first or from the first
at or after the demo's clock now (`from=` on the queue's header; Back still
reaches the ones before). Studio scans the demo first when it isn't in the
Master Demo Queue, and the tab shows what it is doing. The buttons are
greyed while DoD Studio isn't running, a demo is still loading (the tab says
"Demo is loading..."), or no demo plays. A review whose first highlight is in
the demo the player has already read, by the player's own name for it
(`IDemoPlayer::GetFileName`), seeks in it instead of loading it again (#1400):
From the start seeks back, From here forward, and Studio's Review highlights
does the same. One the player is still loading is waited for, then seeked
in, rather than loaded a second time (#1578). The hook log says why when it
loads instead (another file, no `viewdemo` demo, or the 2017 build, whose
player was never checked for the name). An `ask` typed while
the demo still loads waits for it to finish loading (three minutes at most),
then asks; `ask here` keeps the clock it was typed at. A wait that gives up
says so on the tab ("Not sent to DoD Studio: ..."), and one typed while an
earlier request is still on its way is refused, as a second `ask` is.
While a review runs, the viewer's spectator buttons (`+attack`, `+attack2`,
`+jump`, `+duck`, `+use`) do nothing in an HLTV demo, so a stray click can't
move the camera off the highlight's player (#826), and the console refuses
the commands that move the demo or the camera (seeks, `dem_*`, `viewdemo`
and other loads, `stop`, `disconnect`, `spec_mode`, `ds_spec_target`,
`spec_autodirector`, `mirv_input`, ...) with one line saying so; a typed
`host_framerate` or `spec_autodirector_internal` is put back
(#855). The lists are in `src/review_lock.rs`; `ds_demo_review` itself
always works.
Each answer goes to Studio as a `[dod-studio] REVIEW` line on the events
pipe. See `src/review.rs`.

### `ds_hud_overview_layout`

`ds_hud_overview_layout <full|mini> <x> <y> <w> <h>` places and sizes DoD's
overview map; `default` releases one back to the engine. With no arguments,
lists both maps and what the engine currently has. See `src/overview_map.rs`'s
module doc, including why it closes while a spectated player is scoped into a
sniper (the engine's own FOV gate, not this command).

### `ds_spec_target`

`ds_spec_target <player>` puts the camera on a player while watching an
HLTV demo. The number is the one `ds_hud_deathmsg players` lists (1-32).
With no number it says who the camera is on. It refuses a number with no
player, and a first-person demo. See
[`goldsrc_spectator_camera.md`](goldsrc_spectator_camera.md).

### `ds_debug_position`

No arguments. Prints where the view is, as `spec_pos` does while the map has no
overview (once it has one, `spec_pos` prints the overview camera instead): the
eye position, pitch and yaw; the player in view (the one watched in first
person, else your own) with the origin and where the feet are (36 units below
the origin standing, 18 crouched or prone); and the map. For checking an
overview's reach in the game (#581). The line also goes to the hook log.
`goldsrc-hooks/src/position.rs`.

### `ds_debug_texture`

No arguments. Prints the map texture in the middle of the screen while a demo
plays, for reviewing detail textures in the game (#1309): the texture's name,
whether it is on the world or a brush entity (a box, a door) and how far away;
its HD key, `<name>_<hash>`, which is the name of its file in
`dodstudio_hd\world\<style>\` (and that file, when the active style has one);
its line in the map's `<map>_detail.txt`, or that it has none; which file that
came from; and the map. The detail file is the one the engine reads:
`dod_addon\maps\` (only with `-addons`, which every Studio launch has), else
`dod\maps\`, else `dod_downloads\maps\`. The first one found is read whole, so
a line missing from it is missing even if another folder's copy has one. The
view is the one on screen: the recording player's in a POV demo, the
spectated one in an HLTV demo, HLAE's camera under `mirv_input camera`. The
HD key needs the HD texture hook, which installs when the game starts with a
`dodstudio_hd` folder; without it the line says the key is unknown. The lines
also go to the hook log. `goldsrc-hooks/src/debug_texture.rs`.

### `ds_debug_msglog`

`ds_debug_msglog <name>... | all | clear` dumps chosen DoD user messages and
their payloads to the log file, forwarded to the game untouched. See
`src/msglog.rs`'s module doc.

### `ds_hud_objectives`

Places the territory-flag icon row and the objective timer beside it, or
draws them bigger for high resolutions. The game draws both ~117px lower at
1080p while spectating than in a POV demo. See
[`goldsrc_objective_icons.md`](goldsrc_objective_icons.md).

| subcommand | does |
| --- | --- |
| `ds_hud_objectives offset <y>` | y the objective icons are drawn at |
| `ds_hud_objectives xoffset <x>` | x the icon row starts at |
| `ds_hud_objectives timer <y>` | y the objective timer is drawn at (no x -- the game hardcodes it) |
| `ds_hud_objectives scale <1..8>` | draw the icons (with their capture bars and player counts) and the timer that many times bigger, from the next frame (#891); each grows from its top-left corner, so `offset`, `xoffset` and `timer` still place that corner, and the game's own icon x scales with the timer so the row stays clear of it. `scale 1` or `scale default` is the game's own size. Not on the full overview map (`_cl_minimap 1`), where the icons sit at map positions |
| `ds_hud_objectives count_scale <1..8>` | draw the `1/2`-style player count under a flag that many times its size, whatever `scale` is (#943): it keeps the game's place, its top-left corner 4 px in from its icon's left and 4 px under it (both times `scale`), and grows from there. `count_scale default` (the default) draws it at `scale`, as big as the icons |
| `ds_hud_objectives <any> default` | hand that one back to the default layout: the game's, or with `ds_spec_hud_below_bar 1`, while spectating, just below the spectator bar, or at the top as in a POV demo while it's hidden |

### `ds_debug_hd_misses`

Lists every texture that kept its original this session, map by map, grouped
by why: the HD file is for a different version of the texture, there's no HD
file (naming the file that would match), the file couldn't be used, or it
was left alone on purpose (tool textures, blank sprites, per-player skins). A
texture several maps use is listed under each. `ds_debug_hd_misses <map>`
shows one map; `ds_debug_hd_misses clear` forgets the list.

### `ds_debug_hang_test`

`ds_debug_hang_test <seconds>` (1 to 120) stops the game's engine thread
that long on purpose, so you can see the hang reporter
(`ds_debug_hang_report_seconds`) write its `HANG:` block and dump on this
install. It runs only when the game was started with the launch option
`-ds_hang_test`, and then only at the main menu (no demo playing, no level
loaded): a demo's commands and a server's `stufftext` reach it too, neither
may freeze your game, and neither can set a launch option. A demo's commands
can still be waiting in the engine's buffer after its playback ends, so the
menu check alone would not stop them. Set `ds_debug_hang_report_seconds` at
least 2 s below the stall first (`2`, then `ds_debug_hang_test 5`): a stall
no report can follow (the reporter off, a debugger attached, too short) is
refused with the reason. The stall sits in the command's own handler, under
the engine's `Cbuf_Execute`, so the block should name that function on
either engine build (#1406). Its `HANG:` line says it was made on purpose,
and its dump is a `hangtest_` one, of which only the newest is kept, so it
never pushes out a real freeze's dump. While it runs Windows shows the game
as "Not Responding" after about 5 s, and on both engine builds the last 0.7 s
or so of the game's sound repeats; the game draws again when it ends.
A refusal repeated frame after frame is logged once, then as a count. Studio refuses it in Initial and Scheduled Commands
(`docs/command_tiers.md`).

### `ds_player_spray`

Player sprays and crosshairs per player in demos, and switching your own
spray (#428). Who gets what is Studio's **Configuration > Players**: a table
of players (by SteamID, or by name when there is none), each with a spray (a
PNG from the game's own `<game>\logos\` folder, any size, RGBA, or **From
the demo**) and a crosshair (a 64x64 tile of a sprite in `<game>\sprites\`, picked from a 4x4
preview), and what everyone not listed gets:

- **Fallback spray, POV demos** and **Fallback spray, HLTV demos:** one
  fallback PNG (the default) or no spray, for players not listed and when
  From the demo finds none. With no PNG picked, a spray the demo saved is
  drawn as it is, and any other shows nothing;
- **Crosshair:** the game's own (the default: the viewer's `cl_xhair_style`
  tile of `customXHair.spr`, as without the table) or one sprite and tile.

Studio mirrors the table to `%APPDATA%\dod-studio\goldsrc_hooks_players.txt`
whenever it changes (it never writes into the game install for this); the
hook rereads it when its time changes, checked once a second, and applies it
only while a demo plays and `ds_player_overrides` is 1. Players are
looked up through the engine's player info: SteamID first, then the name,
ignoring case.

**Sprays.** One rule for both demo types, and who the camera follows plays
no part: when a player sprays, the wall shows the PNG the table gives that
player, or the fallback.

- **Every spray from a PNG** -- a listed player's, and every fallback PNG --
  is a spray the hook builds from the PNG and shoots in place of the
  engine's, whether or not the demo saved one for that player: the same in
  every demo, at the Players tab's **Spray size** (the longer side, 64 by
  default, 96 or 128; the picture's shape kept). It needs no HD textures;
  with them on, its upload is swapped for the PNG itself at the largest
  power of two `gl_max_size` allows, drawn at the built size. A size change,
  like any other spray change, reaches sprays built after the table is
  read again.
- **"No spray"** is a fully transparent spray, shot the same way. It is
  drawn rather than skipped because skipping would need another patch
  inside `CL_ParseTEnt` on both builds; this path is the one already checked
  on both.
- **"From the demo"** (a listed player) draws the spray the demo saved,
  untouched, at its real size. With none saved (the player joined before the
  recording, or any HLTV demo), it is the fallback for that demo type: never
  the engine's bullet-hole stand-in.
- **Lambdas** (#1322). A server with no custom spray for a player places the
  stock lambda (`}lambda06`, decal index `0x6a`) as a `TE_WORLDDECAL` with no
  player attached, so the rule above can't name anyone. In a POV demo, a
  lambda that lands along the recorder's aim within 128 units, at any moment
  of the 0.3 s before it arrives, is the recorder's and gets their table
  spray, unless the recorder has a `TE_PLAYERDECAL` of their own anywhere in
  the demo: someone with a working spray isn't placing lambdas, so that is a
  teammate beside them. Every other lambda names no player and gets the
  fallback for the demo type, or nothing with "No spray". The hook reads the
  demo file for this on a thread of its own when a POV demo starts, about a
  second for 40 MB, and a lambda that arrives before that ends counts as
  nobody's. The hook log's `spray lambda:` lines say what each one became and
  why. (`goldsrc-hooks/src/spray_lambda.rs`, measured on 42 demos and 636
  lambdas from 6 POV players, their HLTV demos and solifotw-pb2.)

How: `CL_ParseTEnt`'s `customdata` test asks the hook for every spray, and
`Draw_DecalTexture` answers each frame with the hook's texture for that
player, from one table for players with no saved spray and one for players
whose saved spray the table replaces (`goldsrc-hooks/src/spray_hltv.rs`;
`tools/verify_hltv_spray_offsets.py`). These detours install once the table
asks for anything and the cvar is 1. The log says `spray: TE_PLAYERDECAL for
<player> (slot <n>, ...) -> <spray>` for each one drawn.

A flip of `ds_player_overrides` reaches sprays loaded after it; a
spray already on a wall keeps its texture, so reload the demo to compare.

**Crosshairs.** The crosshair on screen is the watched player's in an
in-eye view, HLTV or POV (a dead recorder watching a teammate, #1321), and
otherwise the recorder's in a POV demo (free and chase cameras draw none). It changes on the next frame. No code is patched: the hook
already sits on the engine's `SPR_Set`/`SPR_Draw*` in client.dll's own
`gEngfuncs` copy (`hud_sprites.rs`, #808), and when a draw is the
crosshair's -- any rect of `customXHair.spr`, or exactly the stock 24x24
spectator rect of `crosshairs.spr` while in-eye -- it sets the table's
sprite (loaded once per level with the engine's `SPR_Load`, after checking
the file is a Half-Life sprite), draws its tile centred where the game
centred its own, and sets the game's sprite back. When the crosshair shows
stays the game's: `ShouldDrawCrossHair`, `ds_hud_hide_crosshair` and
`ds_spec_match_pov`'s hides are untouched. In a POV demo it needs the
viewer's `cl_xhair_style` at 1-16: style 0 is DoD's classic crosshair, which
draws no tile to swap. Details: `docs/goldsrc_crosshair.md` §3.

| subcommand | does |
| --- | --- |
| `ds_player_spray` | lists the PNGs in `logos\` and your spray's size |
| `ds_player_spray <name>` | makes `logos\<name>.png` your spray for live play: writes `dod\tempdecal.wad` (the game's spray file -- the one file in the game's folder the hook writes, because that is what the command is for; sides in steps of 16 and the file at most 20480 bytes, the most a server takes, so a square picture is 112x112; 8-bit, 255 colours, transparent where the PNG is) and keeps `tempdecal.wad.dodstudio-backup` of the original the first time. The engine reads the file when it connects, so it shows from the next connect; a demo already playing draws the sprays it recorded |
| `ds_player_spray players` | each player in the demo with their name, SteamID, whether the Players table lists them and the spray they get, then whether the detours are on |

`cl_logofile` and the game's `.cfg` files are left alone. Refused in a
capture batch's Initial and Scheduled Commands (`docs/command_tiers.md`): a
batch draws recorded sprays and would only change the file on disk.
Source: `goldsrc-hooks/src/spray.rs`, `goldsrc-hooks/src/spray_hltv.rs`
(offsets checked by `goldsrc-hooks/tools/verify_hltv_spray_offsets.py`).

### `ds_player_change_name`

Renames a player everywhere their name shows during playback: the kill
feed, the scoreboard, the aim-at-teammate name, the voice icon, chat, the
capture lines and the join and team lines (#1021). The demo files stay as
they are.

```
ds_player_change_name add id <slot | SteamID | self> [in <demo>[,<demo>...]] to <new name>
ds_player_change_name list
ds_player_change_name remove <n>
ds_player_change_name clear
```

- **`id`**: a SteamID in any form `ds_hud_deathmsg block` takes
  (`STEAM_0:1:5550002`, `[U:1:11100005]`, `7656119...`; `ds_hud_deathmsg
  players` lists them), a slot (1-32), or `self`, the recording player of a
  POV demo. Bots have no SteamID, so they go by slot.
- **`in`**: one demo, a comma list, or `*` patterns, matched against the
  loaded demo's file name without `.dem` (`in wsod25_r03_*`). Without `in`,
  every demo.
- **`to`**: the new name, up to 63 characters; quoted when it has spaces or
  any of `: , ( ) { } '`. No `%`. Unquoted, the console splits a name at
  `:` and `,` and loses the spaces beside them (`dicE[: :]Alex` arrives as
  `dicE[::]Alex`), so the pieces are glued back with a warning that shows
  the name as it now reads.
- `self` or a slot without `in` gets a warning, not a refusal: "self is a
  different player in each POV demo; add `in <demo>` or use a SteamID".
- Refused, with the reason: `add` without `id` and `to`, any unknown word, a
  value given twice, a bad id, a name too long.
- When two renames match one player, one with `in` wins over one without,
  then the one added last. `add` with the same `id` and `in` again changes
  that rename's name instead of adding another.
- `list` numbers the renames and says who each one renames in the demo
  playing now; `remove <n>` takes that number.

How: a detour of `client.dll`'s copy of `pfnGetPlayerInfo` (slot 21), which
hands out the new name; the names the hook itself looks up go through the
engine's own table, so SteamID matching always sees the real player. The
server wrote the sender's name into each chat line, so `SayText` is rewritten
too (the game then colours the new name, since it finds the detour's name in
the line), and a `TextMsg` argument equal to a renamed player's real name
(`*<name> joined Axis`) is swapped. A name over 31 characters lifts the kill
feed's copy cap (`strncpy(..., 32)` into its 64-byte fields) to 63; checked by
`goldsrc-hooks/tools/verify_killfeed_name_cap_offsets.py`. Source:
`goldsrc-hooks/src/player_names.rs`, `goldsrc-hooks/src/deathmsg/name_cap.rs`.

### `ds_map_hide_asset`

`ds_map_hide_asset` stops the game drawing an asset -- a sprite, model
or brush entity, named by its file path -- here, specific world entities by exact model
path: map sprites, props (`.mdl`), brush entities (`*12`). It keeps a list,
shaped like HLAE's `mirv_matte_entities` but by model path rather than entity
number (a path stays the same across demos):

- `ds_map_hide_asset list` (or no arguments): what is hidden.
- `ds_map_hide_asset add <model-path>...`: hide these too.
- `ds_map_hide_asset del <model-path>...`: stop hiding these.
- `ds_map_hide_asset clear`: stop hiding anything.

It is an allow-list, not a blanket toggle: `all` is refused. It was
`ds_hide_sprite`, then `ds_hide_entity` (#333); neither was in
a release, and both names are gone. "Asset" because #614 extends it to the
same paths drawn as temporary effects and particles.

It checks the same list in each place DoD draws a model or sprite (#614):
world entities and the engine's temporary effects (shell casings, blood
sprites, popped helmets) in `HUD_AddEntity`, and DoD's own particles (impact
debris, the grenade dirt cloud `sprites/effects/adrian/dirt_puff.spr`, smoke
trails, splashes, snow) where they are made. The status says where each path
was seen: `seen as an entity`, `an effect` or `a particle`. Since #808 the HUD's own 2D sprites are reachable too, through client.dll's
`SPR_Load`/`SPR_Set`/`SPR_Draw*` engine-function pointers: name the sheet
(`ds_map_hide_asset add sprites/hud_icons.spr` hides everything drawn from
it) or one icon by its name in `sprites/hud.txt` (`ds_map_hide_asset add
icon_bandage`; the file names every icon with its sheet and rectangle, and the
whole rectangle is the key, since `number_0` and `icon_mg_deploy` share a
corner). A name that is not in `hud.txt` is refused. `list` ends with the
sheets the HUD has drawn so far and the `hud.txt` names each holds, so there
is no need to open the file. The crosshair and whole HUD elements still have
their own switches (`ds_hud_hide_crosshair`, `ds_hud_hide_teammate_info`). The
status, bare or in `ds_debug_status`, says whether each path has
matched anything this session, so a typo no longer fails silently. See
`src/hide_asset.rs`'s module doc.

### `ds_ui_panel`

Opens DoD Studio's own window in the game, or closes it if it's open. It sits
with GameUI's windows, so press ESC for the menu to see it. The playback
controls are along the top and the console along the bottom, both always in
view, with real tabs between them, like the Options and Find Servers windows
(Demos, Highlights, Settings, Commands, Review, Problems); the window is never smaller
than they need (#899). In a bigger window the lists, the console and the long
boxes grow, and everything else stays beside its label. The grip between the
tabs and the console, dragged up or down, shares the height between them, and
stays where it was left after a restart (with `ds_ui_remember_layout 1`); in
the smallest window the console is its input line alone. On the 25th Anniversary build, whose text grows with
the screen above 720 lines, the whole layout grows with the text as far as the
window has room for it (#899). The playback controls start with the name of
the demo playing. Their buttons do what the VCR bar's do, so a demo has to be
playing under `viewdemo`. The console has the real console's history, input
line and Submit button (Enter submits), and a **Hook status** button that runs
`ds_debug_status`. The slider, the time label, the VCR bar's buttons from Start
to Stop, with the icons they have there, and the console's controls are the
original ones, lent by their windows while ours is open and handed back when it
closes; with no VCR bar to lend its buttons, ones with text stand in for them.
The Demos tab lists the demos, with each one's map and date, and loads one
with no demo playing. Click a column heading to sort by it; the boxes above
filter by name or map (Search), map, HLTV or POV, and age in days.
The Highlights tab lists every life with a kill in the demo playing
(player, kills, weapons, time). A POV demo lists only the recording player's,
named in a greyed-out Player box; an HLTV demo lists everyone's, the Player box
narrows them, and Go also puts the camera on that player in first person
(`spec_mode 4` and `ds_spec_target`). Go or a
double-click jumps to 5 s before the first kill. It reads Studio's analyzer cache
(`%APPDATA%\dod-studio\analyzer_cache`), so a demo Studio's Demo Analyzer or
Master Queue already read shows at once; anything else is analysed in the
game, with a progress bar, and saved there for Studio too. That analysis
starts as soon as a demo plays, with the window open or not; while it or the
demo player's own load still runs, a strip along the top of every tab says how
far each has got (`Loading: Demo 45%   Highlights 60%`, #797). A demo too big for
the game's memory (analysis takes about 12 times the demo's size; the
pre-Anniversary game has under 1 GB free) is refused with a note to open it in
the Demo Analyzer instead. On the
Settings tab, every setting on this page a player would change is listed under
its area's heading (Spectating, HUD, View, Players, Map, Sound, Demo playback,
DoD Studio window, HD textures), with `hud_draw` and `r_drawviewmodel`; left out
are what Studio sets itself (`ds_spec_lock`, `ds_capture_*`,
`ds_player_overrides`) and `ds_debug_*` (#899). A control named `cvar_<name>`
is bound to that cvar: a check box for on/off, a dropdown for the settings with
a few values (`ds_hud_overview_players`, `ds_hud_overview_team_marker`,
`ds_view_show_own_blood`, `ds_demo_fast_load`, `ds_demo_ex_interp_max`) and for
`ds_hd_style` (the styles built on disk). It shows the live value, so a value a
`.cfg` set shows, and a value none of a dropdown's entries has shows as itself.
The tab is for trying settings out while you watch (#1825): a click sets the
value for this session, as typing it in the console does, and nothing is
saved. Studio's Initial Commands, and any `.cfg` they `exec`, run at every
demo load and set theirs again. **Copy as commands** puts the settings you
changed on the tab on the clipboard, one `name value` line each: those that
differ from before you changed them, at the value they have now. Paste them in
`autoexec.cfg`, in a config of your own that one runs, or in Initial Commands;
not in `config.cfg`, which the game rewrites as it closes, without the `ds_`
lines. A setting that `config.cfg`, or a config it runs such as `movie.cfg`,
sets too has to change there: those run after `autoexec.cfg`. The console lists
the commands too. **Undo my changes** puts every setting changed on the tab
back to what it was before. The one exception to "nothing is saved" is the
game's own `hud_draw`, which the game writes to `config.cfg` itself when that
file isn't read-only, so to keep a value for it use Initial Commands.

Until #1825 the tab saved each click to `dodstudio_ui\settings.cfg` and the
game applied that file at every start, after the configs. The file is no longer
applied, written or deleted. While it holds settings the game isn't at after 5
seconds of drawing, when your configs have run, the console says so at each
start, a line at the top of the tab says how many, and its **Copy old
settings** button copies them as commands and then renames the file to
`settings_old.cfg`, which ends the notice. A file with nothing the game isn't at is renamed at once.
Studio lists them too, in the warnings under Initial Commands (Capture >
Commands): each one a clip now records without, so not one that a command of
the batch sets, nor one your configs or the default already have at that value.
A `Settings.res` edited in build mode has neither button until `ds_ui_panel
reset`, which puts every tab's own layout back.

The Settings tab scrolls with the mouse wheel or its ▲/▼ buttons
when the window is too short for every row. The list lives in
`goldsrc-hooks/src/settings_tab.rs` and `Settings.res` is generated from it: a
new setting is one row there, and a test fails while `Commands.txt` has a
setting the tab neither lists nor leaves out on purpose.

The Problems tab (#1602) lists what went wrong in this game, which the console
says among everything else: a refused command, a setting or feature that can't
work on this build, a file of the player's that can't be used, a damaged demo,
what a batch lost. One line each with the PC's time, the newest on top; one
about a demo starts with the demo's name, cut in the middle when it is long. One
said again goes back on top with a count (`(x3)`), one demo's apart from
another's. It keeps the last 100 until
the game closes, and **Clear** empties it. The tab's name says how many lines
came since it was last open (`Problems (2)`), and opening it takes the number
away. Nothing pops up and the window never opens for one;
`ds_ui_show_problems 1` also shows each on the game screen. Replies to typed
commands, status listings and news that needs nothing done stay in the console.

`ds_ui_panel [1|0|reset|<tab>]`: bare opens or closes it, `1` opens, `0`
closes, `reset` writes the default layouts back and rebuilds the window, and a
tab's name (`ds_ui_panel highlights`) opens it on that tab; `playback` and
`console`, tabs until #899, open it on the tab it was on, `console` with the
keyboard on its input line. With `ds_ui_viewdemo_in_panel 1`, a bare `viewdemo`
opens the window.

The hook also writes DoD Studio's main menu to `dod_addon\resource\GameMenu.res`
(DoD Studio, Resume/Disconnect in a demo, Options, Quit), shown when the game
is launched with `-addons` (#412); `dod\resource`'s menu is never written, and a
`dod_addon` menu without the "DoD Studio" mark is left alone.

The layouts are in `dod_addon\dodstudio_ui\` (or `dod\dodstudio_ui\` when the game has no `-addons`, or while only that one exists, as before #415): `DodStudio.res` for the window and
one each for the playback controls, the console and the tabs (`Playback.res`, `Console.res`, `Demos.res`, `Highlights.res`, `Settings.res`, `Commands.res`, `Review.res`, `Problems.res`), and `ReviewForm.res` for the review's kill range and note form (#1139), written
the first time and never overwritten. The empty `...Slot` controls in
`Playback.res` and `Console.res`, and `Playback.res`'s own buttons from Start to Stop, mark where the lent controls go. Edit a tab in-game with Ctrl+Shift+Alt+B on it, then
Save; give the window its default size first, since Save writes the places the
controls have at the window's size now. A button's `Command` can be a VCR command (`play`, `pause`, `faster`,
`slower`, `stepf`, `stepb`, `start`, `end`, `stop`, `load`, `events`, `save`)
or `engine <console command>`; on a button of ours in the place of a lent one, a VCR command has `vcr ` in front (`vcr play`), which tells it from the lent one's. See `src/studio_panel.rs` (#408).

## Stock settings the hook extends

Every stock cvar the hook extends has its own `ds_` setting, defaulting to `0`, because a stock cvar is not a fix's switch (`docs/hook_setting_rules.md`, "Stock look by default"): the weapon list kept off screen under `hud_fastswitch 1` is behind `ds_hud_hide_weapon_list` (#1822), and the red crosshair that `cl_dynamic_xhair 1` opens while a POV demo's recorder runs is behind `ds_hud_crosshair_follow_dynamic` (#1823). Both are in the table above.

## Renamed from `dodstudio_` (#555)

Every name above used to start `dodstudio_`. #555 renamed all 60: the prefix is
now `ds_` (shorter to type, and nothing in the engine, DoD's client or HLAE has
a name starting with it), and the word after it is the area the name belongs
to, as HLAE's `mirv_movie_*` are: `ds_spec_` (watching another player),
`ds_hud_` (drawn on screen), `ds_view_` (the recording player's own
first-person view), `ds_player_` (the players, as everyone sees them), `ds_map_`
(the level), `ds_sound_`, `ds_demo_` (playback), `ds_capture_` (capture
batches), `ds_ui_` (DoD Studio's window and the game's windows), `ds_hd_` and
`ds_debug_`. Subcommands and their options did not change
(`ds_hud_deathmsg font ...`, `ds_capture_batch start`). The table below is the
whole list; the signed-off one, with the names open PRs add, is on #555.

- **The old names stop working.** The game has no aliases for them, so a
  `dodstudio_` line typed in the console, or left in a config, does nothing.
- **Studio's own saved lists move by themselves:** Initial Commands, Scheduled
  Commands and every command profile are rewritten to the new names the
  first time the new version loads its settings.
- **Copy old settings on the in-game window's Settings tab** (#1825) copies a
  line with an old name under its new name.
- **Your own `.cfg` files are never changed.** The Commands tab's warnings list
  every line in `config.cfg`, `autoexec.cfg` and the configs they `exec`
  (such as `userconfig.cfg` or `movie.cfg`) that still uses an old name,
  with the name that replaced it. Typing an old name in Initial or Scheduled
  Commands suggests the new one.

**Renamed since:** `ds_hud_hide_hints` is `ds_hud_hide_mg_hint` (#1819): the
hint box it also hid has `ds_hud_hints_follow_ah` now. `ds_view_use_cl_bob`
(0.2.0 and 0.2.1) is `ds_view_follow_cl_bob` (#1847), the name saying it
follows the viewer's own `cl_bob`. `ds_hud_hide_voice_menus` (0.2.0 and 0.2.1)
is `ds_hud_hide_command_menus` (#2511), since it hides the command menu too.
They move the same way as the #555 names above: Studio's lists by themselves.
Unlike the `dodstudio_` names, they still work in the game, as
deprecated names (#1877): the hook registers each as a command that passes
its arguments on to the new name and prints
`ds_view_use_cl_bob is deprecated: it now sets ds_view_follow_cl_bob. Use the new name.`
in the console, so a cfg run by hand or from a bind, a map cfg
(`ds_map_run_cfgs`) and the hook used without Studio all keep working and say
which name to use. Typed bare, an old name shows its new name's value, as
typing the new name does. A number for a setting is set at once, in order with
the lines around it, when the game would store that exact number (it keeps six
decimals, so `0.1234567` would not be); anything else is passed on as a line
of its own, which runs after the lines already waiting (the rest of the cfg,
and any `exec` after it). That line is refused, with a line saying so, when an
argument holds a quote, a `;`, a control character or bytes that are not text,
or when it would be longer than the 1,023 bytes the console runs whole
(`goldsrc-hooks/src/old_name_notice.rs`). Studio's Commands tab treats an old
name and its new one as one setting, so a config's `ds_view_use_cl_bob 1`
against an Initial Command's `ds_view_follow_cl_bob 0` is a conflict. The exception is
`ds_hud_hide_hints`, whose new name hides only the MG prompt: passing its `1`
on would bring the hint box back without a word, so it sets nothing and only
prints `ds_hud_hide_hints is now ds_hud_hide_mg_hint` with how to hide the
hint box, as every renamed `ds_` name did from #1857 (the `MEANING_CHANGED`
list in `goldsrc-hooks/src/old_names.rs`; a later rename is passed on unless it
is added there). The old names are not in
`goldsrc-hooks/ui/Commands.txt` or Studio's suggestions, but being commands
they do show in the game console's own type-ahead, without a value. The Commands tab also
names such a line in the configs the game runs at start (`config.cfg`,
`autoexec.cfg`, `valve.rc` and the files they `exec`, such as `userconfig.cfg`) and the
files Initial Commands `exec`, so it moves off the deprecated name. The
`dodstudio_` names above print nothing.

The old -> new list the app uses is `goldsrc-hooks/src/old_names.rs` (Studio's
copy: `studio/src/console_renames.js`). Folder and file names that start with
`dodstudio_` (`dodstudio_hd`, `dodstudio_ui`, `dodstudio_helper.cfg`,
`dodstudio_goldsrc_hooks.dll`, the hook log) did not change.

| old name | new name |
| --- | --- |
| `dodstudio_batch` | `ds_capture_batch` |
| `dodstudio_run_in_background` | `ds_capture_run_in_background` |
| `dodstudio_schedule` | `ds_capture_schedule` |
| `dodstudio_stay_behind_while_capturing` | `ds_capture_stay_behind` |
| `dodstudio_debug_cloak_instead` | `ds_debug_cloak_instead` |
| `dodstudio_debug_hd_misses` | `ds_debug_hd_misses` |
| `dodstudio_debug_keep_detail_cache` | `ds_debug_keep_detail_cache` |
| `dodstudio_debug_log_spectator_target` | `ds_debug_log_spectator_target` |
| `dodstudio_debug_log_texture_loads` | `ds_debug_log_texture_loads` |
| `dodstudio_debug_log_weapon_model` | `ds_debug_log_weapon_model` |
| `dodstudio_debug_msglog` | `ds_debug_msglog` |
| `dodstudio_debug_position` | `ds_debug_position` |
| `dodstudio_debug_status` | `ds_debug_status` |
| `dodstudio_ex_interp_max` | `ds_demo_ex_interp_max` |
| `dodstudio_demo_fast_load` | `ds_demo_fast_load` |
| `dodstudio_demo_other_drives` | `ds_demo_other_drives` |
| `dodstudio_reload_demo` | `ds_demo_reload` |
| `dodstudio_review` | `ds_demo_review` |
| `dodstudio_seek_by` | `ds_demo_seek_by` |
| `dodstudio_seek_skip_between` | `ds_demo_seek_skip_between` |
| `dodstudio_seek_to` | `ds_demo_seek_to` |
| `dodstudio_hd_enabled` | `ds_hd_enabled` |
| `dodstudio_hd_style` | `ds_hd_style` |
| `dodstudio_deathmsg` | `ds_hud_deathmsg` |
| `dodstudio_hide_clan_text` | `ds_hud_hide_clan_text` |
| `dodstudio_hide_crosshair` | `ds_hud_hide_crosshair` |
| `dodstudio_hide_hudelement` | `ds_hud_hide_element`, retired in #342 |
| `dodstudio_hide_map_text` | `ds_hud_hide_map_text` |
| `dodstudio_hide_scoreboard` | `ds_hud_hide_scoreboard` |
| `dodstudio_hide_voice_menus` | `ds_hud_hide_command_menus` |
| `dodstudio_objectives` | `ds_hud_objectives` |
| `dodstudio_overviewmap` | `ds_hud_overview_layout` |
| `dodstudio_hud_map_players` | `ds_hud_overview_players` |
| `dodstudio_hud_map_team_marker` | `ds_hud_overview_team_marker` |
| `dodstudio_show_demo_scope` | `ds_hud_show_scope` |
| `dodstudio_allow_shaders` | `ds_map_allow_shaders` |
| `dodstudio_clear_decals` | `ds_map_clear_decals` |
| `dodstudio_hide_asset` | `ds_map_hide_asset` |
| `dodstudio_hide_hand_signals` | `ds_player_hide_hand_signals` |
| `dodstudio_player_overrides` | `ds_player_overrides` |
| `dodstudio_spray` | `ds_player_spray` |
| `dodstudio_mute_voice_commands` | `ds_sound_mute_voice_commands` |
| `dodstudio_spec_deathcam` | `ds_spec_deathcam` |
| `dodstudio_hide_spectator_bars` | `ds_spec_hide_bars` |
| `dodstudio_hide_hltv_messages` | `ds_spec_hide_hltv_messages` |
| `dodstudio_spec_lock` | `ds_spec_lock` |
| `dodstudio_spec_match_pov` | `ds_spec_match_pov` |
| `dodstudio_spec_target` | `ds_spec_target` |
| `dodstudio_console_in_panel` | `ds_ui_console_in_panel` |
| `dodstudio_demo_list_count_subfolders` | `ds_ui_demo_list_count_subfolders` |
| `dodstudio_demo_list_folders` | `ds_ui_demo_list_folders` |
| `dodstudio_demo_list_hide_empty` | `ds_ui_demo_list_hide_empty` |
| `dodstudio_demo_list_show_counts` | `ds_ui_demo_list_show_counts` |
| `dodstudio_panel` | `ds_ui_panel` |
| `dodstudio_remember_window_layout` | `ds_ui_remember_layout` |
| `dodstudio_resizable_windows` | `ds_ui_resizable_windows` |
| `dodstudio_viewdemo_in_panel` | `ds_ui_viewdemo_in_panel` |
| `dodstudio_hide_headshot_red_screen` | `ds_view_hide_headshot_red_screen` |
| `dodstudio_hide_screen_shake` | `ds_view_hide_screen_shake` |
| `dodstudio_pov_live_bob` | `ds_view_follow_cl_bob` |

## Keeping this in sync

Manual, like the rest of this crate's docs -- there is no generator from
`commands.rs`. Each PR that adds or changes a `ds_*` entry should
update this file the same way it already updates `README.md`'s own
control-surface list; the two lists should never drift apart. One that changes
how a clip looks or sounds is also on Studio's Commands page (#1325):
`studio/src/commands_page_data.js` and `studio/src/strings/commands_page.js`.
Players also read the wiki, where each name has its own page:
`docs/wiki/commands/` (`docs/wiki/README.md` says what goes on one).
`source-checks` fails while a name has no page or its page has the wrong
default.
