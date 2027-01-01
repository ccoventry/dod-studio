# `viewdemo` from the inside (issue #405)

What `viewdemo` does with a demo, established offline against both movie
installs' `DemoPlayer.dll`, `Core.dll`, `hw.dll` and `GameUI.dll`, and
cross-checked with ReHLDS's reconstruction of the same code
(`rehlds/HLTV/DemoPlayer`, `rehlds/HLTV/Core`, `rehlds/HLTV/common/DemoFile.cpp`).
Written for the question behind #405: can the capture batch move from
`playdemo` to `viewdemo`, so each clip is reached by a jump rather than a
`host_framerate` fast-forward?

> **Status 2026-10:** the jump is built as `ds_demo_seek_to` / `_by` /
> `ds_demo_seek_skip_between` (`goldsrc-hooks/src/demo_seek.rs`), and #405
> (batch under `viewdemo`) is closed. Long forward jumps dropped joins and team
> picks (#596); PR #601 fixed that by stepping them 5 s per frame.

`goldsrc-hooks/tools/verify_demo_seek_offsets.py` re-checks every binary fact
below that code depends on.

## Two different players

| | `playdemo` | `viewdemo` |
| --- | --- | --- |
| Reads the file | `hw.dll`, one frame at a time as playback reaches it | `Core.dll`'s `DemoFile`, the whole file, into an HLTV world |
| Plays back | the file stream | the world, by the player's clock (`DemoPlayer.dll`) |
| Can jump | no | yes: `IDemoPlayer::SetWorldTime` |

`DemoPlayer.dll` exports only `CreateInterface`; `demoplayer001` is a
singleton (its factory returns one static object), and `hw.dll` fetches it once
(`hw.dll+0x32698` pre-Anniversary). The vftable is the HL SDK `IDemoPlayer.h`
order, 47 slots, in both builds, although the two DLLs are different compiles
(138 KB and 48 KB). The field offsets used here are the same in both.

## Three clocks

A moment in a demo has three times, and only one of them is visible in the game:

| Clock | What it is | Where it shows |
| --- | --- | --- |
| **The demo bar** (`m:ss:cc`, e.g. `15:13:67`; `cc` is hundredths) | Server time: the last `SvcTime` the player has read. The analyzer's `GameTime.viewdemo_offset`, and the clock `ds_demo_seek_to` jumps on. | The `viewdemo` bar; the only clock a person can see. |
| File time | A frame header's `time`, from the recording's start. The two differ by the world time at the first frame: `monday-wsod25_r07_m1_h1_hltv` starts at world time 30.03, so bar = file + ~30 s. | Parsers and the `dem` crate. |
| The hook log's `[demo N]` | Client time since launch, about file + 3 s, varying per run. | `goldsrc-hooks`' log. |

Every time written for a person, in a PR body, a results file, a findings row or a test step, is the demo bar's `m:ss:cc`, never raw seconds (992.38 is written 16:32:38): nobody can see seconds anywhere in the game. A pasteable console line writes the same moment as `ds_demo_seek_to` reads it, `m:ss.cc`, `h:mm:ss` or seconds (`16:32.38` or `992.38`; the bar's own form is read as `h:mm:ss`, so `16:32:38` means 16 hours, or refused once the hundredths reach 60, as `15:13:67` is). `tools/agent-kit/demo_find.py` prints a kill's time on both clocks. Raw seconds in a report that names no clock are file time until shown otherwise.

## 1. `ConsoleCommand` (type 3) frames: kept, and run like `playdemo` runs them

The scheduled-command mechanism depends on this, and it holds.

- **Loading.** `DemoFile::ReadDemoPacket` (`Core.dll+0x7860` pre-Anniversary)
  reads a type-3 frame as 64 bytes and appends it, with its type byte, to the
  demo-data buffer. The next network frame that carries entities gets that
  buffer as its `demoData` (`Server::ProcessMessage`), so the commands are
  stored against the world frame they were written before.
- **Playback.** `DemoPlayer::ReadDemoMessage` (slot 45) runs
  `ExecuteDemoFileCommands` on every world frame between the last one it sent
  and the one it sends now. Type 3 there calls the engine wrapper's slot 27
  (a validity check) and, if it passes, slot 28 (add to the filtered command
  buffer).
- **Same filter as `playdemo`.** In `hw.dll`, wrapper slots 27 and 28 are
  thunks to the very two functions `playdemo`'s own type-3 reader calls
  (`hw.dll+0x111b4`: `cmp al, 3`, read 64 bytes, check at `+0x1dce0`, add at
  `+0x27350`; the 25th Anniversary build has the same pair at `+0x199f25`).
  Those are also what `svc_stufftext` uses (`Server tried to send invalid
  command`, `cl_filterstuffcmd`). So any command a batch runs today under
  `playdemo` passes the same gate under `viewdemo`, including HLAE's
  `mirv_recordmovie_start`.

Caveats:

- **A forward jump runs the skipped frames' commands in one burst.** See
  "Jumping" below.
- **At most 61 per world frame.** The demo-data buffer is 4010 bytes
  (`push 0xfaa` in `Server::Init`, both builds), and each command takes 65. If
  the frames before one network frame overflow it, all of them are dropped for
  that frame, silently. The batch writes about ten at demo start (the Initial
  Commands plus the app's own), and none of the demos checked has more than 28
  in a row.
- **`dem_forcehltv 1` drops them.** `Server::ProcessMessage` keeps demo data
  only when not forcing HLTV. Default is 0. (ReHLDS source; not re-derived from
  the binary.)
- **A POV demo played with `dem_forcehltv 1` never runs `CHud::Think`**
  (measured, PRE, `tr2.dem`, #1462): the recorder's `ResetHUD`, `YouDied` and
  `SetFOV` messages still set the HUD's FOV, and nothing resets it, so from the
  recorder's spawn to their death it sits at 0 and DoD's `StudioDrawModel` skips
  the in-eye viewmodel (it does under 90, the scoped-in rule).
  `goldsrc-hooks/src/hltv_fov.rs` puts `Think`'s spectator FOV back each frame.

## 2. The trailing directory: followed, and ours is right

`docs/goldsrc_dod_quirks.md` said `viewdemo` crashes on directory-offset
mismatches, which is why the batch used `playdemo`. There is no recorded
experiment behind it, and nothing found here reproduces it.

`DemoFile::LoadDemo` seeks to the header's directory offset, reads the entry
count and entries, and starts at `entries[0].offset`; each `NextSection`
(type 5) frame jumps to the next entry's offset. A bogus entry count falls back
to reading straight on from the header ("WARNING! Demo had bogus number of
directory entries!"); a bad frame length stops playback with a warning. It does
not read the entries' frame counts.

The count is read into the reader (`this+0xb68`), which stays loaded between
demos, and a file cut off before its end has no directory to read it from
(its header's offset is past the end), so the read reads nothing. As a
session's first demo the count is 0 and the bogus path plays the file up to
the cut; after another demo it still holds that demo's count, the count
passes, and playback starts at an offset that isn't a frame
(`WARNING! DemoFile::ReadDemoPacket: message length > MAX_POSSIBLE_MSG`,
nothing loaded). Measured on PRE (2026-12-16, #1983): a cut POV demo loaded 0
packets as a batch's second demo and 58,552 (680 s, up to the cut) as the
first. `goldsrc-hooks/src/demo_directory_reset.rs` zeroes the count before the
read on both builds, so the cut file loads as it does first in a session.

On that path `Core.dll` counts two sections (PRE `+0x770a`, 25th Anniversary
`+0x4ab9`: `mov dword ptr [esi], 2`), and each `NextSection` frame read adds
one: below the count it reads straight on, at it the demo ends. Some demos have
two `NextSection` frames in a row between the loading part and playback, where
the whole demo's directory points past both. Cut off, such a demo ended there:
the first 80% of `ktps8w8-dyelife_ih_saints_h1_p1` loaded 58 packets and none of
its playback, with the hook and without it, while two demos with one such frame
played up to their cut (PRE, 2026-12-29, #2273). How many demos have two hasn't
been counted. `demo_directory_reset` makes that count 1,024, the most a
directory may have, so a cut-off demo ends where its frames do. That number is
written while the demo loads, in the same command that loads `Core.dll`, so the
hook loads it a moment before the first `viewdemo` runs and patches it then. A
`+viewdemo` typed on the game's launch line runs before the hook has wrapped the
command, so its demo still plays as in the stock game.

The patcher (`native/src/patch/engine.rs`) shifts each later entry's offset by
the bytes injected before it, grows each entry's length by what it injected,
and moves the header's directory offset by the total. A frame walk of nine
demos -- four preview demos with injected director events, two decal-flush
outputs and three others -- found every entry's offset and length equal to the
real segment boundaries. Studio's Launch Preview sends `viewdemo` the
original demo over the hook DLL's pipe (#434).

### Updates that name a packet the server no longer had (#2297)

`svc_deltapacketentities` and `svc_clientdata` name the packet they build on
by the low byte of its sequence number. The server takes that packet from a
ring of its last 64 for the client, by the low six bits, and never checks its
age (`SV_CreatePacketEntities`, `SV_WriteClientdataToMessage` in ReHLDS). When
the recorder's acknowledgements stall for 64 packets or more (0.64 s at 100
packets a second), the slot has been written again: the update is built on the
newer packet, and names the old one. (A server for one player keeps 8 packets,
not 64; the fix below leaves a stall there alone.)

`playdemo` throws away an update that names a packet 63 or more back
(`CL_FlushEntityPacket`), as the live game did. `Core.dll`'s `Server` keeps
the last 256 packets by low byte (`m_SeqNrMap`), finds the old one and builds
on it. When that gives fewer entities than the update declares, the demo
player sends the game that many blank ones, and playback stops with "Server
disconnected" (`Illegible server message - svc_bad` under `dem_forcehltv 1`),
wherever a play or a seek step lands on such an update; a jump clean over
them gets past.

Measured (2026-12-24, both builds) on `solifotw-greetz1`, which stopped at
5:35:53: eight updates (88001 to 88019) name packet 87935, 66 to 84 back, whose
slot had held 87999 since. They list 5 entities and declare 54; built on 87935
they hold 47, and on 87998 (87999 never reached the recorder) all 54. Of 438
POV files from 35 recorders, 8 from 6 recorders hold such updates, and only
that one comes up short: the others play on, with players where the older
packet had them for a moment.

`goldsrc-hooks/src/demo_old_updates.rs` puts it right before each packet is
read: every name 64 or more back leads to the newest recorded packet that was
in that slot or before it (`analysis::server_frames`). When the slot's own
packet was lost, what changed in it is lost too: a player can be off by that
packet's movement, and an entity that entered in it is missing until an update
lists it, or, if it changed since, is built from only the fields that changed,
as in the stock game. When one is missing the hook lowers the packet's entity
count to what it holds (`World::AddFrame`'s argument), since blank entities are
what stops playback; `ds_debug_status` counts these. An entity that left in the
lost packet stays, and the highest-numbered one is dropped in its place for
those packets.

A name 1 to 63 back always leads where `Core.dll` itself has it, so a demo with
no older name builds as before. (Names are one byte: in a stall of 256 packets
one names itself, and gets the packet before it.) An HLTV demo is left alone:
the proxy that wrote it finds the packet it builds on by its whole number, and
sends a full update when it no longer has it (`World::WriteFrame`), so its
names are always right. The hook keeps its own list of the packets read, and
starts it over when the demo player clears its table (the next demo) or
restarts its numbers. Studio's repaired copies do hold old names without a
stall: the frames that fill a hole carry client data (the recorder's weapon,
health and view) that names one packet for the whole hole
(`analysis/src/repair/snapshot.rs`), and the fix builds those on the packet the
game's own ring of 64 would. `analysis/examples/old_base_probe.rs` lists a
demo's old names and what each update holds with and without the fix.

Repair writes the same thing into a copy (`analysis/src/repair/old_names.rs`),
for a player without the hook, with two differences, since `playdemo` plays the
copy too. An update exactly 63 back gets a nearer name as well (the oldest
recorded packet less than 63 back): `playdemo` throws it away otherwise, and in
`solifotw-greetz1` that packet, 87998, is the one the eight updates after it
are built on. And each count is set to what its update holds, more or fewer,
since `hw.dll` allocates the packet from it. Where nothing recorded is near
enough (the connection dropped completely for 62 packets or more), the update
keeps its name and only gets its count: `playdemo` throws it away as before.
When packets are lost late in a stall of 256 packets or more (such a drop, or
acknowledgements that still arrive but that late), the name looks recent again,
`playdemo` doesn't throw such an update away and holds other entities than
`viewdemo`, so no count fits both and the repair is refused. Only a demo with a
place where `viewdemo` stops is offered it (`server_frames::stall_stop_secs`,
kept with the scan); a demo repaired for holes or a cut gets the step too.
`playdemo` then builds on updates it threw away before.

## 3. The camera: still DoD's client

`viewdemo` does not compute the view for an HLTV demo, so it does not get
around DoD's client discarding `DRC_CMD_CHASE`/`DRC_CMD_INEYE` (#222), and it
is no route to #206 (closed since: `ds_spec_lock`, see
`docs/goldsrc_spectator_camera.md`).

- `Server::ParseHLTV` marks an HLTV demo (`HLTV_ACTIVE`), and an HLTV world's
  frames get no `demoInfo` (the recording client's view).
  `IDemoPlayer::GetDemoViewInfo` returns without touching the view when a frame
  has none (`DemoPlayer.dll+0x3b92`: `frame->demoInfo` at `+0x54`). A POV demo
  does carry it, and there `viewdemo` does drive the view from the recording.
- Director events are not dropped either. `Server::ParseDirector` hands each
  `svc_director` to the player's events list (the editor's list) instead of the
  frame, and `WriteCommands` sends them to the client as `svc_director` when
  playback crosses their time. `DRC_CMD_CAMERA` is sent with its entity
  zeroed, `DRC_CMD_TIMESCALE` is applied by the player itself, and everything
  else, `INEYE` and `CHASE` included, reaches DoD's client exactly as under
  `playdemo`.

## 4. HLAE recording

Settled by use: the user has captured movie clips under `viewdemo` for years,
always after the demo finished loading. Item 1 adds that the batch's own
injected commands reach the console the same way they do now.

## 5. Load time

The whole demo is read into the world before `IsLoading()` clears, at most 33
network packets per engine frame (`Server::RunFrame`, `cmp eax, 0x20; jg` at
`Core.dll+0x10db3`), while playback has already started. Network frames in
three demos, and the engine frames that takes:

| demo | size | length | network frames | engine frames | at 100 fps | at 300 fps |
| --- | --- | --- | --- | --- | --- | --- |
| `wsod25_grp2_h2_hltv_8_preview` | 29 MB | 21 min | 40,805 | 1,237 | 12 s | 4 s |
| `bandits-ktps5w10-map2-anzio-over-allies-milo` | 91 MB | 21 min | 113,764 | 3,447 | 34 s | 11 s |
| `wsod25_ply2_m3_h2_dyelife` | 450 MB | 125 min | 672,418 | 20,376 | 204 s | 68 s |

`wsod25_ply2_m3_h2_dyelife` holds seven maps, and `viewdemo` stops at the
first map change (`docs/features.md`, #217), so it loads only its first:
1,372 s of demo, 121,513 packets (#1295). The frame rate while loading is
measured below; memory is not: the world keeps every frame (`SetBufferSize(-1)`), inside a 32-bit
process. The console prints `Demo file completely loaded.` when the loader
disconnects, which is what `IsLoading()` reports.

Measured on #797 (both builds, the DoD Studio window open or closed): the
loader runs about 163 engine frames a second, 59.6 s of demo per wall second.

**With the hook DLL** the cap is a time budget instead (#798,
`ds_demo_fast_load`, on by default, `goldsrc-hooks/src/fast_load.rs`).
A detour over the counter's `inc eax` through its `cmp eax, 0x20`
(pre-Anniversary `Core.dll+0x10db2`, 8 bytes; 25th Anniversary `+0x12db9`,
7 bytes) redoes the increment and the store, calls into the hook, and
compares the count against what it returns, so the engine's own `jg` still
decides: no cap while this frame's loading has taken under the budget (8 ms
by default), the engine's `0x20` once it has. A frame therefore still reads
at least 33 packets. `0` returns `0x20` every time, the engine's own decision.
`Core.dll` loads with the first `viewdemo`, so the patch goes in then, found
by signature; `tools/verify_fast_load_offsets.py` checks both builds' loops
(the count's init, the span, what follows the `jg`). The hook log has one
`fast_load:` line per load with its time, packets and frame times.

**Which budget (#1295).** Measured 2026-10-31 on both builds with
`game_probe`, the hook DLL from dev, `wsod25_ply2_m3_h2_dyelife` (its first
map, 121,513 packets), 2560x1440 windowed behind other windows
(`ds_capture_run_in_background 1`), `fps_max 164.5`, two runs each (shown
`run 1 / run 2`). Load time is the hook's `fast_load:` figure; it includes
the map's own load, one frame of 3-5 s, so the reading column takes that
frame out. Frame rates while loading are 1000 / the median and 99th
percentile frame times of the same line.

| build | budget | load time | reading | median fps while loading | 1% low while loading |
| --- | --- | --- | --- | --- | --- |
| PRE | Off (`0`) | 27.7 / 25.7 s | 23.3 / 22.5 s | 164 / 164 | 75 / 139 |
| PRE | 8 ms (`1`) | 12.7 / 12.4 s | 9.3 / 9.2 s | 110 / 110 | 100 / 101 |
| PRE | 16 ms | 13.9 / 12.0 s | 10.6 / 8.7 s | 57 / 58 | 22 / 54 |
| PRE | 33 ms | 11.8 / 14.0 s | 8.5 / 10.2 s | 29 / 29 | 17 / 10 |
| PRE | 50 ms | 15.0 / 11.8 s | 11.7 / 8.3 s | 19 / 19 | 9 / 13 |
| PRE | 100 ms | 15.6 / 11.4 s | 12.2 / 8.1 s | 10 / 10 | 5 / 5 |
| POST | Off (`0`) | 35.1 / 26.9 s | 26.1 / 22.5 s | 164 / 164 | 45 / 143 |
| POST | 8 ms (`1`) | 13.8 / 13.9 s | 9.3 / 9.5 s | 109 / 109 | 98 / 80 |
| POST | 16 ms | 13.2 / 13.2 s | 8.8 / 8.7 s | 58 / 58 | 54 / 51 |
| POST | 33 ms | 13.0 / 12.9 s | 8.6 / 8.4 s | 29 / 29 | 17 / 18 |
| POST | 50 ms | 12.8 / 12.8 s | 8.4 / 8.2 s | 19 / 19 | 13 / 13 |
| POST | 100 ms | 13.5 / 13.0 s | 8.6 / 8.3 s | 10 / 10 | 4 / 4 |

Once loaded, every run played at 164-165 fps (the `fps_max`), whatever the
budget. 8 ms reads the demo in about 40% of stock's time and holds about
110 fps while it does. Every larger budget reads it within about a second of
8 ms (half a second sooner on POST), because a 9 ms frame is already almost
all reading: the extra time per frame only means fewer frames. And the frame
rate falls with the budget, to about 58 fps at 16 ms and 29 at 33, which is
visibly choppy until the demo has loaded. So 8 ms stays the default, and the
Settings tab's choices say which way is faster and which are choppier. Run 2
of PRE 33 ms overlapped a compile; the spread between runs elsewhere is
other agents' games and builds on the same PC.

`Core.dll` also holds 256 entities per frame on the pre-Anniversary build
(1024 on the Anniversary one); see the entity-limit entry in
`docs/goldsrc_dod_quirks.md`. That limit is the same `viewdemo` or not.

Why ESC reloads a demo under `-demoedit` was not found offline.

## Jumping

The events list's **Goto** (`GameUI.dll`, `CDemoPlayerDialog`) is
`SetWorldTime(event time, false)`, `ExecuteDirectorCmd(event)`,
`SetPaused(true)`. `SetWorldTime` only stores the clock; the next frame does
the rest, and a forward jump is **not** a teleport:

- `WriteCommands(last frame time, clock)` sends every director event between
  the two, and only the clock moved.
- The type-3 loop runs every world frame's commands from the last one sent to
  the new one.

A backward jump runs neither, since both ranges are empty. So "events between
the old and new position do not fire" is true going back and false going
forward, where the in-between events arrive all at once and only the last
camera state is visible.

The engine already has `dem_jump <seconds>` (relative, then pauses),
`dem_start`, `dem_pause <0|1>`, `dem_speed <rate>` and `dem_save`, all from
`DemoPlayer.dll`.

**`dem_jump` is relative, and past the end it shows the start (#1465).**
`dem_jump 293` typed at 4:50 goes to 9:43, not to 4:53 (ReHLDS
`DemoPlayer::CMD_Jump` is `SetWorldTime(atof(arg), true)`). Measured on
both builds with `ktps8w3-dyelife_ih_anzio_h2` (POV, the demo runs 0:05 to
22:27): `dem_jump 20` at 5:36 landed at 5:56, `dem_jump -30` from there
landed at 5:26 and played on from it, and `dem_jump 590` at 5:35 landed at
15:25. `dem_jump 9000` put the clock at 165:25; the player then held it at
the demo's last frame (22:27), but the view froze on the demo's first frames
(warm-up, "Clan Match Begins in : 142 mins") and the client clock went to
-8,524 s. That is what looked like "a jump back lands at the start" in
#1452's probe: it typed absolute times into `dem_jump`, so its third jump
ran past the end of an 18-minute demo. It is the engine, not the hook:
nothing in the hook moves the clock on a `dem_jump` (the #893 gap skip
logged nothing). So to go back by an amount, `dem_jump -<seconds>` (it
pauses); to go to a time, `ds_demo_seek_to <seconds>` (it doesn't pause, and
going back in an HLTV demo it replays from the start so names, teams and
zooms are right).
A jump past the end is undone with `ds_demo_seek_to`.

`ds_demo_seek_to <seconds>` and `ds_demo_seek_by <seconds>`
(`goldsrc-hooks/src/demo_seek.rs`) jump without pausing and refuse while the
demo is still loading. With `ds_demo_seek_skip_between 1` they also move the
two "last sent" marks (`this+0x3c0`, `this+0x3d8`) to the landing frame, so
the next frame runs that frame's commands and nothing before it. The client
then never hears of a player who joined on the way, so a capture batch's own
seeks (and Watch in Game's, which plays a batch file) run what they pass
whatever the setting says, as does `ds_demo_forcehltv_now`'s seek back; nor does it suit a POV demo, whose type-3 frames
are the player's own key presses.

### One message per jump, and what overflows it (#596)

The player sends a jump's whole catch-up as **one** message, built in its
64 KB `m_DemoStream` (ReHLDS `DemoPlayer::WriteDatagram`):

- `World::WriteFrame(frame, lastFrameSeqnr, ...)` adds the reliable data and
  user messages of every frame after the last one sent, each only if it still
  fits. That is where a jumped-over player's `svc_updateuserinfo`, team and
  score messages travel.
- `WriteCommands` then adds the director events with no such check. A stream
  that overflows is cleared whole, the console prints `Demo data stream
  overflow.`, and the player carries on from the landing frame alone.

A 20-minute jump in an HLTV demo did exactly that on 2026-10-04
(`ds_demo_seek_to: 90.10 -> 1335.30 s`, then the overflow line): a player
who joined 6:42 into the recording had no name in the kill feed and no team,
the scoreboard counted 0 Allies and 0 Axis, and `ds_spec_target` found
no such player. Players already on the server when the recording began were
fine, since their info is in the signon data.

So `ds_demo_seek_to`/`_by` take a forward jump of more than 5 seconds in
5-second steps, one per sent frame (each step waits for `m_LastFrameTime` to
reach it). Measured with `analysis/examples/seek_burst.rs` on four HLTV
demos: no 5-second window held more than 55 KB of network data, entities
included, and the catch-up leaves entities out. `ds_demo_seek_skip_between 1`
jumps at once, as before.

### Backward jumps in an HLTV demo (#830)

A backward jump replays nothing: `WriteDatagram` moves the "last sent" mark
to the frame before the landing, so only the landing frame goes out, and the
client keeps whatever the later position left it. In a POV demo that is
mostly harmless (the zoom, for one, is in every frame's client payload). In
an HLTV demo each player's zoom comes only from the `HLTV` user message,
sent once per change and kept by `client.dll` in a 64-slot table nothing
else resets (`goldsrc-hooks/src/hltv_fov.rs`): after Review's Replay a sniper
scoped in at the landing showed unzoomed, because they had unscoped by the old
position. Teams, scores and names had the same staleness.

So in an HLTV demo `ds_demo_seek_to`/`_by` take a backward jump as: clear the
zoom table, set the clock to the demo's start, wait for that frame to be
sent, then step forward to the target as above. Every message before the
landing arrives in order. On `wsod25_grp2_h1_hltv` a jump back to 15:40
took 182 steps, 1.4 s on PRE and 1.7 s on POST. The table is also cleared
whenever a demo is loaded, since `client.dll` stays loaded between demos.

### Backward jumps in a POV demo (#1085)

A POV demo is not harmless either: a jump back kept the later position's
flags, capture icons and scoreboard (an Allied star on a flag the Axis held,
later kills and deaths in every row; PRE and POST, tested 2026-11-06 on 4 POV
demos from 4 players). So every backward jump now starts over, POV included;
only `ds_demo_seek_skip_between 1` still jumps back at once.

A POV demo starts over from its first recorded frame, not the clock's start:
its clock starts at the LOADING frames, often minutes before the recording
(#893, `demo_seek.rs`), and stepping through that gap costs 10 waited frames per 5 s
step with nothing to send (7-15 s a rewind). Jumping to 0.01 s before the
first frame after the gap, as the player's own gap jump would, skips no
message (the LOADING frames' sign-on was read at load) and took 1.0-2.6 s on
5 POV demos from 5 players. Each rewind steps to exactly `hud_deathnotice_time`
before the landing, empties the kill feed there and steps on, so the feed
shows only the kills of that last notice lifetime, not the last few the steps
replayed from earlier (`demo_seek/rewind.rs`). A forward stepped seek does the
same: without it, a jump from 878.7 to 978.6 s in `solifotw-pb2` landed with three
kills from before the last 10 s still up, on PRE and POST. A seek made while
another is still stepping (two quick presses of the Playback tab's -10, Review's
Next twice) counts a relative time from that seek's target, not from the clock
mid-steps, and steps even when short, so the feed is emptied of what the first
one's steps replayed (`demo_seek/chain.rs`). The kills replayed after the
clear need their time put right too: the HUD stamps each notice with its own
clock (`gHUD.m_flTime`), which runs in real time and ignores the demo clock's
jumps, so every kill of those last 10 s came out stamped as new and stayed up a
full 10 s past the landing (PRE, rr2/thunder/pb2: 9.97-9.99 s left on every
notice, where playing in leaves 0.05-7.5 s). So after the clear the steps are
0.5 s, each notice is noted with the step it arrived in, and the landing
re-stamps it to its kill's demo time plus the lifetime, counted in the HUD's
seconds from the engine's client clock (`deathmsg/seek_restamp.rs`, #1392).
`m_flTime` stands still while the console or the game menu is up, so a seek
typed there stamps every kill alike; equal stamps are matched to the kills by
order. A plain forward stepped seek shorter than a lifetime keeps the kills
already up and re-dates them too, rather than emptying the feed. A capture batch goes back with its
`back` line (`goldsrc-hooks/src/batch.rs`).

The dead bodies have the same trouble (#1601). A body is a temporary effect
that `client.dll` makes from a `ClCorpse` message (1.6 to 3.6 s after the kill
for the 38 bodies of the two demos in `test-fixtures/`) and keeps on the
client's clock: it lies for `cl_corpsestay` seconds, then sinks for 5 s. The
steps replay every body of the demo so far in a second or
two, so after a jump they all lay there as new and sank together. Now a rewind
frees the later position's bodies, a body that would have sunk by the demo time
reached is freed on the way, and the landing gives each one left the age it
would have there, in the client's seconds, counted from the middle of the step
it arrived in (`goldsrc-hooks/src/demo_seek/bodies.rs`; what the game keeps of
a body, `demo_seek/body_clock.rs`, checked by `tools/verify_body_offsets.py`).
The short steps start one body lifetime before the landing (`cl_corpsestay`
plus 6 s, 60 s at most), or where the kill feed is emptied if that is earlier:
about 20 more steps than the feed alone needs at the stock settings. So a body
is right to a quarter second; with `cl_corpsestay` raised, one from before the
60 s is right to 2.5 s. A forward stepped seek keeps the bodies already there
and ages them by the time it skips.

### The replayed console commands (#702)

A POV demo's type-3 frames (`+forward`, `-moveleft`, `+speed`...) are
replayed by the steps too, into `hw.dll`'s `filteredcmd_text`, the 16 KB
buffer for text the game didn't type itself. `Cbuf_Execute` runs that buffer
**one command per frame** (both builds), so a 30-minute jump's ~15,000
commands overflowed it about 6,600 times and then drained for 40 seconds of
the demo after the landing, one stale key press a frame. DoD's gun lowering
reads those keys, so the crosshair blinked through the first clip of a
capture batch. A stepped seek now empties that buffer every frame until it
lands, then sends `-forward`, `-speed` and the rest
(`goldsrc-hooks/src/filtered_commands.rs`). The 31:01 clip of
wsod25_grp2_h1_m00cat (PRE): 18 blinks under 0.1 s before, none after, the
same as reaching it by fast-forward.

## Demos on another drive (#376, #776)

`viewdemo` and `playdemo` take a path relative to `dod\`, `../` included,
and nothing else. Where that comes from, read out of both installs' DLLs
(#776): every demo open ends in the file system's `Open(name, "rb", pathID
= 0)` -- `hw.dll`'s `FS_Open` for `playdemo`, `Core.dll`'s
`DemoFile::LoadDemo` (through `DemoPlayer.dll`'s `IDemoPlayer::LoadGame(char*)`,
slot 41) for `viewdemo` -- and `FileSystem_Stdio.dll`'s `Open` only tries
`<search path> + name` for each search path in turn. Nothing on the way
checks the name (the "Relative pathnames are not allowed" test belongs to
`record`, `appenddemo` and the other demo-editing commands). So on the
pre-Anniversary build `viewdemo "D:/x"` is "Coudn't open demo file"; on the
25th Anniversary build its `Open` first asserts `!strchr(pFileName, ':')`
(`BaseFileSystem.cpp` line 471, `_wassert`: a fatal dialog), the assert the
old version of this section mentioned without a place.

**With the hook DLL**, `viewdemo "D:/folder/demo"` works
(`ds_demo_other_drives`, `goldsrc-hooks/src/demo_other_drives.rs`):
its `Open` slot adds `D:\` as a search path the first time the drive is
named (`AddSearchPath` takes a path with a drive letter as it is and
appends it last; its own path ID keeps the engine's `GAME` lookups out of
it) and opens `folder/demo.dem` under it, before the original `Open` and
its assert. `tools/verify_demo_other_drives.py` checks the slots and the
assert on both installs. Studio uses it (#779): a capture batch
that seeks, Review highlights and Launch Preview play a demo on another drive
by its full path (the hook's `review_load::viewdemo_line`, Studio's
`native::preview_in_place`), with `ds_demo_other_drives 1` sent first.
Studio knows a DLL can by the marker `demo_other_drives::FULL_PATH_MARKER`
in the DLL file; for an older DLL a batch copies such a demo into `dod\`
(`native::patch::source_copies`) and a preview is refused, saying why
(#2269).

**Without it**, a demo on `D:\` needs a path under `dod\`, so Studio copies it
there or patches a copy (above). Studio used to offer + Link Folder to Game, a
directory junction at `dod\demos\<name>` (#376, #764); it was removed once the
hook played demos in place (#779). A link made earlier still works: the game
follows it like any folder, for opening and for the Load Demo list (#409).
Studio's own walks skip every junction and symlink and stop at a depth cap
(`native::sys::folder_walk`); the hook's walks read the entry kind from the
listing, which never follows a link.

## What this means for moving the batch

Nothing found blocks it. Today's patched chain demos would run under
`viewdemo` with their commands intact. The design the issue describes -- the
hook holds the clip list and seeks through it by world time -- is the one that
needs the skip: without it, a jump over earlier clips replays their
`mirv_recordmovie_start`/`stop`. Still to measure live: one batch under
`viewdemo`, and the load times above. (`ds_demo_seek_*` is in use; its
forward-jump problem is #596.)

### The first ESC after a second demo (#663)

GameUI's VCR bar (`CDemoPlayerDialog`) treats "the slider's value differs
from the one I set last" as the user dragging it, and seeks there and
pauses. Its `OnThink` only runs while the bar shows, so after a second
`viewdemo` the hidden bar still holds the first demo's slider state, and the
first ESC sent playback to the new demo's first whole second, paused (PRE,
traced: `SetWorldTime(726.00)`, `SetPaused(1)` from 1706 s). The hook keeps
the hidden bar's slider range, value and last value in step with playback
(`goldsrc-hooks/src/studio_panel/hook/vcr_sync.rs`), so that first think
finds nothing changed.
