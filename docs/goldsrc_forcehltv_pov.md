# Watching another player in a POV demo (`dem_forcehltv 1`, #1452)

`dem_forcehltv 1` before `viewdemo` makes the demo player treat a POV demo as
an HLTV one: the spectator camera, `spec_mode`, in-eye on any player, and the
hook's HLTV features (`ds_spec_target`, `ds_spec_lock`, `ds_spec_match_pov`).
The question here is how good another player's first-person view looks that
way, and what it would take to make it look like their own POV.

The case behind it: Caleb ("[H]ard | Tron.bsod") has no demo of their own of an
MG42 run on `dod_avalanche`, round 1, 4:54:19 to 5:12:17 on the viewdemo bar
(Luger kill at 5:06:05), but their teammate Digital*Jedi recorded a POV demo of
that round (`tr2.dem`, a 2004 server build; it parses since #1459).

## Short answer

- **It works for the stretches where the recorder's client was sent the
  watched player.** Then the in-eye view follows them well: their aim, their
  kills in the kill feed, the enemies, blood and impacts, their gunshots (heard
  and, with `ds_spec_match_pov 1`, the animation fix runs on them).
- **Where the recorder's client was not sent them, there is nothing to show.**
  The camera freezes at their last known place. This is the big gap and no
  hook can fill it: the demo does not hold where they were. For Tron's run,
  Jedi's demo has them in 52% of the entity packets from 4:50 to 5:14; the
  first MG42 kill (4:54:19) is not in the demo at all, and of their 23 kills in
  the half only 6 have them in the demo through the 4 s before the kill.
- **With `ds_spec_match_pov 1` the gun disappears.** In-eye with the switch
  on, no view model in any frame on PRE or POST; with `ds_spec_match_pov 0`
  the MG42 is drawn. That is a hook bug and the first thing to fix (below).
- Everything else is close to an HLTV demo's in-eye view, which the hook
  already brings near POV.

**Recommendation:** worth a small follow-up, not a feature build. Fix the
hidden gun under `ds_spec_match_pov` (a bug), have Studio tell the user which
stretches of a player a POV demo holds (the probe below already computes it),
and leave the rest. Rebuilding a player the recorder never saw is not
possible from a POV demo.

For Caleb's run today: play `tr2.dem` with `dem_forcehltv 1`, in-eye on
Tron.bsod (`spec_mode 4; ds_spec_target 7`) with `ds_spec_match_pov 0` until
the gun bug is fixed, from 5:02:04. 5:02:04 to 5:12:17 is all there (their
kills at 5:02:22, 5:02:53, 5:03:83, the Luger at 5:06:05, 5:11:21, 5:12:17).
4:50 to 5:02 is not in the demo: for that part, Jedi's own POV or a chase
camera from Jedi is all there is.

## What `dem_forcehltv 1` does

From ReHLDS's reconstruction of the demo player (`rehlds/HLTV/Core/src/Server.cpp`,
`HLTV/DemoPlayer/src/DemoPlayer.cpp`, `World.cpp`); the binary behaviour
matches what was seen in the game, the code paths were not re-derived from
`Core.dll`.

- `dem_forcehltv` is a command of `DemoPlayer.dll`, not a cvar. It only
  matters at load, checked in
  both builds: the handler (pre-Anniversary `DemoPlayer.dll+0x31e0`, 25th
  Anniversary `+0x24c0`) calls `ForceHLTV(atoi(arg) == 1)`, vftable slot 43,
  which stores the byte at `this+0x39e` and nothing else. Only `LoadGame`
  (slot 41, `+0x4750` / `+0x3470`), which passes it to `Server::LoadDemo`,
  and `NewGame` (`+0x4500` / `+0x3510`), which adds a 2-byte `svc_director`
  to the world's sign-on data when it is set, read it. Studio's Review
  locks it (`review_lock.rs`).
- Stock, typing it while a demo plays does nothing until the next
  `viewdemo`. The hook's `ds_demo_forcehltv_now` (off by default) makes it
  switch the demo there and then: a flag flip cannot, since what the client
  knows about being HLTV (its player slot from the server info, `svc_hltv`,
  the sign-on data, the empty client data) all comes with the connect, so it
  loads the demo again, held paused through the load, and seeks back to the
  same time, pause and speed, in-eye on the recorder going to HLTV
  (`goldsrc-hooks/src/forcehltv_now.rs`). `DemoPlayer.dll`'s
  `ReadDemoMessage` un-pauses the demo and sets the speed to 1 when it starts
  to play, part-way through a load (PRE `+0x4139`/`+0x4141`, POST
  `+0x36d6`..`+0x36e6`), so the switch pauses it again until the load ends.
- The world is marked HLTV and the client gets `svc_hltv HLTV_ACTIVE`, so
  `IsSpectateOnly()` is true and every hook module treats it as an HLTV demo
  (`anim_fix`, `missing_shots`, the spectator modules all ran).
  `ds_spec_skip_recorded_gun_resets` is the exception: it reads from the
  file that the demo is a POV recording and who made it, and lets that
  player's own weapon-animation frames through (#1755). None reached the
  hook in a forced load on POST, as the table below expects.
- The local player becomes slot `maxclients - 1`. If a real player had that
  slot, the engine would treat them as the local player; HLAE's own fix
  (`AfxHookGoldSrc/HltvFix.cpp`, debug cvar `__mirv_fixforcehltv`, on by
  default) makes `CL_IsThirdPerson` return 1 inside `CL_EmitEntities` so they are
  still drawn. In `tr2.dem` (maxclients 14) and the two wsod25 halves that
  slot is empty; in the other 6 demos surveyed below (maxclients 13) it is a
  real player.
- That player also steered the spectator camera: `client.dll`'s
  `HUD_ProcessPlayerState` (`+0x30dc0`) copies the local player's
  `iuser1`/`iuser2` into `g_iUser1`/`g_iUser2` (`+0x31174`, `+0x31180`), so
  every packet carrying them set the camera mode back to 0 (no spectator mode):
  `spec_mode 4` held for one or two frames
  (`solifotw-pb2`, player 13, PRE). The hook keeps the camera while a demo
  plays as HLTV (`goldsrc-hooks/src/forcehltv_camera.rs`, on by default,
  `GOLDSRC_HOOKS_FORCEHLTV_CAMERA=0` turns it off); a real HLTV demo never
  sends its proxy, so nothing changes there.
- The recorder can start out marked dead. The LOADING segment's sign-on
  `ScoreInfo` gives them status 1, as a player not yet spawned
  (`solifotw-pb2`: `[3, 0, 0, 0, 0, 3, 1]`), and the `PStatus 0` of their
  spawn went out in the gap before `record`, so the client holds them dead
  until their next death and respawn (88 s into that recording). Played as
  POV nothing reads it; in-eye on them as HLTV, DoD's dead-target switch
  moved the camera to the next player four seconds on, while they were alive.
  The rest of their `PStatus` messages are there: 20-61 per demo over 36
  `solifotw-*` and 4 KTP halves (`analysis/examples/pstatus_probe.rs`).
  After a `ds_demo_forcehltv_now` switch the hook clears that mark once, if
  their entity's health (2-100) says they live; a real death after it marks
  them dead again and the switch on it works (their death at 10:47: the
  camera moved 4 s later with `ds_spec_lock 0`, PRE and POST), and so does
  a switch landing on their body (10:49.5). Health is no rule to keep on
  every packet: their body read 183, then 1, until their respawn. Anyone
  else dead when the recorder joined keeps the stale mark.
- When the recorder themselves holds that slot, the HLTV world has no entity
  of theirs: in-eye on them is a black screen. 6 of the 36 `solifotw-*` demos
  (recorder slot 12, maxclients 13: khoi1/2, m00cat1/2, rolly, teamo), counted
  by `forcehltv_pov_probe`'s `slot`/`max` columns. `ds_demo_forcehltv_now`
  leaves the camera as it is there and says why (`solifotw-rolly`, PRE).
  In `dodstudio_benchmark_anzio` (slot 12 of 13, PRE) they are there, drawn
  where the last frame's view was (measured; most likely the engine gives the
  local player's entity `cl.simorg`). In-eye, the client writes their eyes back
  to that, so the view climbs 22 units a frame into the sky.
- Every demo-only frame is dropped (`Server::ProcessMessage` keeps demo data
  only when not forcing HLTV), and so is the per-frame `demo_info_t` (the
  recorded view and view model). The client gets an empty `svc_clientdata`.

What that drops, counted by `analysis/examples/forcehltv_pov_probe.rs` over 9
POV demos (`solifotw-pb2`, `solifotw-warwithin`, four KTP season 8 halves by
gorilla, element, db and stealth, two wsod25 halves by warchyld and dyelife,
and `tr2.dem` by Digital*Jedi):

| demo-only frame | per half | what it carried | lost under forcehltv |
| --- | --- | --- | --- |
| type 3 console commands | 1,900-9,100 | the recorder's own commands (`+map`, `+attack`, binds) | yes: nothing the recorder typed runs |
| type 4 client data | every frame | the recorder's origin, angles, weapon bits, FOV | yes (only the recorder's view needs it) |
| type 6 events | 100-390, all the recorder's own | their gunshots: sound, muzzle flash, tracer, shell, impact | yes, and the server never sends them (0 `svc_event`s name the recorder) |
| type 7 weapon anims | 270-76,000 | the recorder's view-model animations | yes |
| type 8 sounds | 1,400-2,700 | the recorder's footsteps and landings (`pl_step*`, `jumplanding`) | yes |
| type 9 client.dll buffer | every frame | DoD's own per-frame demo data | yes |

All of it is the recorder's own, so it matters only when watching the
recorder themselves. Watching someone else, nothing of theirs is in those frames:
their shots come from `svc_event` and their state from the entity packets, as in
an HLTV demo. The recorder's lost gunshots come back through
`missing_shots` (`ds_sound_restore_gunshots`): it logged Jedi's MP44 rounds
"with no fire event" all through the forcehltv sessions.

## What a POV demo holds about another player

The server sends a client only the entities in its PVS, plus whatever the mod
adds. The probe's `FH_TRACK=<entity>:<from>:<to>` mode counts the entity
packets that hold one player. Over a whole half (lower bounds: time dead or
not yet joined counts as missing):

| demo | recorder | teammates | enemies |
| --- | --- | --- | --- |
| `ktps8w10qf-element_soul_m1_saints_h2` | element | 81-86% | 22-31% |
| `ktps8w5-db_thunder_thunder2_h2` | db | 81-85% | 30-37% |
| `tr2.dem` (2004 build) | Digital*Jedi | 23-55% | 17-39% |

On the KTP servers teammates are sent most of the time (the overview map
needs them); enemies about a quarter to a third of the time. The 2004 server
sent only what was in the PVS, teammates included. Tron.bsod (teammate,
entity 7) through their run:

| viewdemo bar | in Jedi's demo |
| --- | --- |
| 4:50:02-4:55:10 | no |
| 4:55:10-4:55:31 | yes (one blip) |
| 4:55:31-5:02:04 | no |
| 5:02:04-5:14:00 | yes |

Their kills in the half with the 4 s before each in the demo: 6 of 23 fully,
6 partly, 11 not at all.

## What the in-eye view looks like (Tron.bsod, PRE and POST)

Measured with `game_probe.py` (Brain account, game kept behind), test DLL
from `origin/dev` 416148b3, `tr2.dem` copied into each install's `dod_addon`
as `ds1452_tr2`, `spec_autodirector_internal 0; spec_mode 4; ds_spec_target 7`,
stepped seek forward (`ds_demo_seek_to`), HLAE frames at 30 fps of demo time.
The same on PRE and POST in every row.

Ranked by how much each hurts a clip:

| # | gap | why | fixable? |
| --- | --- | --- | --- |
| 1 | camera frozen at their last spot whenever the recorder's client did not have them (4:50-5:02 of the run) | not in the demo | no. Studio can say which stretches exist (the probe's track mode) |
| 2 | no gun with `ds_spec_match_pov 1`; the MG42 is drawn with `0` (PRE and POST, 2 s clips each, every frame) | the hook: something under the switch hides the view model in this view. Not the gun lowering: `ds_debug_log_gun_lowered` had the gun up for most of the run and `ds_debug_status` said "the gun is up (lowered 0 of 55)" while it was not drawn. Which part it is was not found | yes, likely small once found: switch the match_pov parts off one at a time in a forcehltv session |
| 3 | odd shapes at the edges of the view at times (a roof, a camo-textured wedge) | map geometry next to them: at Allied Street (5:02-5:12) the rubble-textured wedge and the brick block are `func_wall`s `*134`-`*136` around the first flag, drawn the same in a normal POV demo standing there (`dodstudio-avalanche-povtest1.dem`, PRE). Elsewhere the in-eye camera (origin + DoD's `V_GetInEyePos` 22 or 18 units) can end up against a roof edge, as in HLTV in-eye | not a fault at Allied Street; elsewhere partly: `ds_spec_match_pov`'s prone/crouch heights apply |
| 3a | every map model missing: the sandbags on their platforms, banisters, the tank | DoD draws a map's `env_model`s through one temp entity that `CClientEnvModel::Think` makes; `Think` runs from `CHud::Think`, which this session never calls (as for #1462's FOV), so it was never made | fixed: the hook calls `Think` (`goldsrc-hooks/src/env_models.rs`) with `ds_map_fix_forcehltv_models` (on by default, a fault fix, #2042) |
| 4 | their own footsteps and landing sounds missing | never sent: footsteps are played by each client for itself; a POV demo holds only the recorder's | no (an HLTV demo lacks them too) |
| 5 | movement a little less smooth than a POV | entity updates at the server's rate, interpolated, vs the recorder's per-frame view | no, same as HLTV |
| 6 | HUD: no health, ammo or stamina of their | a spectator HUD; the HUD messages in the demo are the recorder's (`Health`, `CurWeapon` go to Jedi only) | no, not theirs. Same as HLTV |
| 7 | spectator UI: bars, "Press DUCK for Spectator Menu", camera mode name | spectator view | already hidden by `ds_spec_hide_bars`, `ds_spec_hide_text` (on in the user's settings) |

What works as in an HLTV demo: kill feed (their kills, from the demo's
`DeathMsg`s), crosshair (spectator crosshair, hidden for an undeployed MG42 as
in their own POV under `ds_spec_match_pov 1`), other players with their
weapons, blood, wall impacts, explosions' scorch marks, the gun sounds of
every shooter, `ds_spec_lock`/`ds_spec_target` keeping the camera on them,
`anim_fix` (bipod up/down, fire, reload, Luger draw: all logged on Tron).

Watching the recorder themselves (Jedi, in-eye) gives the HLTV-style view of
them, not their POV: it is worse than just playing the demo normally, which
draws the recorded view.

## Screenshots and clips

Kept out of the repo. In the main checkout's `local\review-images\1452\caleb\`:

- `pre_pov_vs_tron_eye.png`: Jedi's own POV at 5:02:30 next to the forcehltv
  in-eye view of Tron at the same moment, then Tron at the Luger kill
  (5:06:05) and an MG42 kill (5:11:21). PRE.
- `pre_tron_eye_run.png`, `post_tron_eye_run.png`: frames through the run,
  frozen until 5:02, then following them.
- `post_knobs_matchpov_gun.png`, `pre_knobs_matchpov_gun.png`:
  `ds_spec_match_pov 1` (no gun) next to `0` (MG42 drawn), HLAE's
  `__mirv_fixforcehltv 0` (inconclusive: the camera sat frozen in that
  stretch) and a chase camera.

Two clips (with a stopwatch, not in the repo) showed the in-eye view of
Tron: 4:52 to 5:18 on PRE and 5:01 to 5:15 on POST. Both were recorded with `ds_spec_match_pov 1`, so without the gun.

## Pitfalls found on the way

- **`dem_jump <t>`** (the demo player's own jump-and-pause) backwards in a
  POV demo landed at the demo's start, not at `t` (PRE). Seek forward with
  `ds_demo_seek_to`. Cause (#1465): `dem_jump` is relative, so these
  absolute times ran past the demo's end, where the view shows its first
  frames; see `docs/goldsrc_viewdemo.md` (Jumping).
- A `viewdemo` of a demo in `dod_addon` leaves `lookahead` looking for it in
  `dod\` ("can't open ...\dod\ds1452_tr2.dem"), so the look-ahead part of the
  animation fix is off for such demos. Fixed in #1463: it looks in the
  engine's search paths, `dod_addon` first with `-addons`.
- After a backward jump `spectator_input_gate` logs "the demo clock went
  back" on every frame (217 lines in one session). Fixed in #1471 (#1464): the
  clock had gone below 0, so the gate's 0 was still ahead of it and was
  cleared again every frame; it is now cleared to the clock.
- PR #1458 drops `+map`/`+mapzoom` "while a POV demo plays", judged by
  `IsSpectateOnly()`. Under forcehltv that is true, so the hook counts it as
  HLTV and lets `+map` through; it does not matter, because forcehltv drops
  the type-3 frames that carry the recorder's presses.
- A POV demo played as HLTV can stop partway with `CL_ParseServerMessage:
  Illegible server message - svc_bad` and drop to the menu. Forced HLTV is
  not the cause. `solifotw-greetz1` on `dod_solitude2` stopped that way at
  5:35.53 on PRE and POST (#2297), and at `dem_forcehltv 0` it stopped at the
  same moment with `Server disconnected`: the recorder's connection stalled
  there, and a run of updates names a packet more than 64 back that the
  server no longer had (`docs/goldsrc_viewdemo.md`). The hook's connection
  stall fix (`goldsrc-hooks/src/demo_old_updates.rs`, on by default) now
  plays it through under both values, and Repair writes a
  `_repaired.dem` copy that plays through without the hook. What still
  stops a forced POV demo in the parser is such a stall with that fix off
  or not installed (`GOLDSRC_HOOKS_DEMO_OLD_UPDATES=0`, or a `Core.dll` it
  doesn't know), or a file whose frames all read but whose content is bad
  (`docs/goldsrc_demo_salvage.md`). For those the
  hook's notice says where the demo stopped and that the game couldn't read
  on ("[DoD Studio] This demo stopped early at 5:35.53: the game couldn't
  read the recording past that point."), without naming forced HLTV or
  calling the file damaged, and with no Repair toast
  (`goldsrc-hooks/src/demo_damage.rs`). When such a stop ends in
  `Server disconnected` or `UserMsg: Not Present on Client` instead, the
  hook says nothing. The hook asks the look-ahead who made the demo on the
  first frame after a forced load, so an HLTV recording, once read (about a
  second later), is reported as before.

## Follow-ups

1. The gun under `ds_spec_match_pov` in a forcehltv view (gap 2).
2. `lookahead` should open the demo the engine actually opened (`dod_addon`,
   subfolders, `../` paths): done in #1463.
3. `spectator_input_gate`'s per-frame log line: done in #1471.
4. If Studio offers "watch another player" for POV demos: show the stretches
   where the demo holds that player (`forcehltv_pov_probe` track mode), and
   start forcehltv playback from there.
