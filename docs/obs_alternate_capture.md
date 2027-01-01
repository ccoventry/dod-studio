# OBS as an Alternate Capture Method

> **Reference, restructured 2026-10.** The feature shipped ([#65](https://github.com/ccoventry/dod-studio/issues/65) closed; code in `native/src/obs/`).
> This file keeps how OBS is driven, what was measured, the failure-mode table and what is still open.
> The superseded design (scene picker, "Building a scene", Option B/C, the Custom Output analysis, staging, batch-lifecycle
> notes, the Render Studio trim reasoning, the original 2026-09-03 update banner) is in `docs/archive/obs_alternate_capture_design.md`;
> sections named below that are not here ("Custom Output", "Does Render Studio still run", "The scene picker") live there.
>
> **The scene is auto-provisioned.** A dedicated `[DoD-Studio]` profile *and* scene, created and
> **re-verified/repaired on every connect** (`native/src/obs/provision.rs`; see its doc comment), so there is no scene picker.
> The "detect and state, never mutate" discipline narrowed to its actual point: never mutate the user's *own*
> profiles/scenes. What a connection check or a batch does switch in their live OBS (the profile, the scene, the mute of
> OBS's own desktop sounds and microphones, which OBS lists by whatever name they have: `GetSpecialInputs`,
> `native/src/obs/own_sound.rs`) is written down and put back when it ends (`native/src/obs/borrowed.rs`).
> A source someone puts into DoD Studio's own scene by hand is muted and put back the same way, never removed.
> `[DoD-Studio] Game Audio` is Studio's own, so a mute on it is taken off for good.
> **Markers now also arrive over the game's events pipe** (`native/src/obs/pipe_tail.rs`, #434 step 1);
> `qconsole.log` stays the source until the pipe connects and for a game without the hook. Where the text below says
> `qconsole.log`, read "log, or pipe".

> [#65](https://github.com/ccoventry/dod-studio/issues/65), in PRs
> [#72](https://github.com/ccoventry/dod-studio/pull/72) (this document) →
> [#73](https://github.com/ccoventry/dod-studio/pull/73) (`probe_obs`) →
> [#74](https://github.com/ccoventry/dod-studio/pull/74) (the feature).
>
> **What has actually been run:** a full batch producing playable clips with audio; a cancel
> mid-recording; OBS killed between blocks; OBS killed mid-recording; dod-studio killed mid-batch and
> recovered on restart. Every failure path in the table below except the stall watchdog.
>
> - OBS Game Capture captures the HLAE-injected `hl.exe` — verified against a real frame.
> - `qconsole.log` carries the per-block signal at **21–40 ms**, measured over a 17-block batch under
>   the heaviest I/O configuration the pipeline has.
> - Every obs-websocket request the design needs exists on the install tested.
>
> **Not built (as of 2026-10, unchanged):** the Render Studio trim pass (staging item 6, now
> [#84](https://github.com/ccoventry/dod-studio/issues/84), open). The wall-clock/disk comparison
> was measured on 2026-10-26: see "Standard settings, and OBS against HLAE".
>
> See "Measured against a live OBS". **One claim was refuted rather than confirmed:** the wall-clock
> saving is small — the real prize is disk. See "What OBS actually buys".
>
> **Scope, set by the user 2026-08-28**, narrowing the issue's own title:
>
> - **Not a replacement.** It sits alongside the existing capture path.
> - **An alternate option for people who care less about quality** and want the convenience.
> - **Separate HUD is out.** "That won't work with OBS", and it is not wanted here. No effort goes
>   into HUD compositing on this path.
>
> Prerequisite reading: `docs/direct_to_video_capture.md` (#42, shipped in PR #68) answered how a
> non-BMP capture artefact flows through take verification, Render Studio's admission predicate and
> export routing. Several of its answers transfer directly and are cited rather than re-derived.
> `docs/goldsrc_dod_quirks.md` and `docs/hlae_protocols.md` hold the engine facts.
>
> **Everything below marked *(unverified)* needs an experiment.** The sections that are settled are
> settled by reading this repository's own code, or — where it says so — by the probe run recorded
> under "Measured against a live OBS" below.

---

## Standard settings, and OBS against HLAE (2026-10-26, #645)

Measured on one PC (RTX 3070 Ti, 2560x1440, OBS 32.2.2), the 25th Anniversary engine (POST), the
same three clips from two POV demos by one recorder (m00cat, BAR multi-kills, 64 s of game time),
the game kept behind other windows the whole time (Studio's default). HLAE ran direct-to-video,
utvideo, 300 fps.

### What Studio sets (`native/src/obs/provision.rs`, every connect)

| Setting | Value | Why |
|---|---|---|
| Output mode | **Advanced** with NVENC (OBS 31+), Simple otherwise | Simple mode's NVENC setup can't keep up with 120 fps at 1440p (#1060, below). Studio writes Advanced mode's encoder file itself |
| Recording encoder (NVENC) | H.264, preset P4, single pass, no lookahead, no B-frames, constant QP from **OBS Quality** (Standard: 16) | holds 120 fps at 1440p; see "Encoder and quality" below |
| Recording quality (Simple mode) | Indistinguishable (`HQ`) | constant QP: 16 on NVENC at 2560x1440. A new profile records "Same as stream", **6 Mbps CBR** |
| Encoder | the one OBS picked for this PC (the profile's default) | NVENC here; undoes a switch to x264. On AMD, Intel or x264 Studio keeps Simple mode: their fast settings are unmeasured |
| Colour | NV12 (I444 for Max), Rec. 709, limited range | OBS's defaults, and what the render step and editors read an H.264 file as |
| Container | Hybrid MP4 (OBS 30.2+) | a killed OBS leaves a playable file; the finished file is a plain MP4 (VEGAS opens it) |
| Replay buffer | off | |
| Canvas and output | the game's resolution | as before |
| FPS | Configuration's OBS Capture FPS, **120** by default | 120 holds at 1440p with the Advanced-mode encoder (#1060, below) |
| `[DoD-Studio] Game Audio` sync offset | **-270 ms** | waveOut's latency, see the sound paragraph below |

Settings written over obs-websocket only take effect when OBS rebuilds its outputs: changing the
quality preset without that made the next `StartRecord` fail, with OBS's "Failed to start recording"
box in front of the user's windows. So after a change Studio switches to another profile and back.
Only Studio's own `[DoD-Studio]` profile is written. NVENC's keyframe interval stays at 250 frames
(~2 s at 120 fps); the head and tail trim (#84) re-encodes anyway.

**How Studio writes Advanced mode's encoder settings.** obs-websocket can write a profile's
`basic.ini` but not its `recordEncoder.json`, so Studio writes that file itself. It finds the
profile's folder by writing a fresh marker (`[DoDStudio] ProvisionMarker`) through obs-websocket,
which saves `basic.ini` at once, then looking for it under `%APPDATA%\obs-studio\basic\profiles\`
and a portable OBS's `config\obs-studio\` beside each running `obs64.exe`. The profile round trip
below then makes OBS read the file. If the folder isn't found, or OBS is older than 31 (its NVENC
encoder named these settings differently), the profile stays in Simple mode, never Advanced mode on
OBS's NVENC defaults (10 Mbps CBR). Picking "OBS's own" under OBS Quality switches it back to
Simple mode too.

The game side, OBS mode only: `fps_override 1; fps_max <2 x OBS FPS>; gl_vsync 0` in the helper cfg,
and `-wavonly` on the launch line.

### Measured

| | HLAE (direct-to-video, 300 fps) | OBS before (fps_max = OBS rate) | OBS with the settings above (120 fps) |
|---|---|---|---|
| Batch wall clock, 3 clips | 6 min 6 s (the target drive's write speed was the limit) | 2 min 3 s | 1 min 55 s |
| Disk written | 110 GB | 3.3 GB at CQP 16 (about 0.05 GB at 6 Mbps) | 3.3 GB |
| Render step | needed (ProRes; ~17x the footage length at 300 fps, measured earlier) | optional: Source copy | optional: Source copy |
| Frames OBS repeated with the game moving | 0 by construction | 1.5-2.1% | 0.07-0.37% |
| OBS frames skipped (encoding or render lag) | n/a | 0 | 0 |
| Sound | sound.wav, in sync | **silent** | -32 to +25 ms from HLAE's |
| Sound at the clip start | cut by `stopsound` at the first frame | ~250 ms of silence (once audible) | runs on unbroken |

**The demo's own freezes are in both.** m00cat's recording freezes for 100-380 ms at a time (lag in
the recording itself): HLAE's take repeats frames there too (17% of one clip). The "repeated" row
counts only OBS frames repeated while HLAE's take of the same moment was moving (the two files
aligned on their freeze patterns).

**Sound was silent behind other windows.** The engine plays through DirectSound, which silences a
program whose window isn't in front (HLAE's sound.wav is unaffected: it mixes its own). `-wavonly`
plays through waveOut instead, which keeps playing; its cost is 241-299 ms of latency, which the
source's -270 ms sync offset takes back out. A hook that keeps DirectSound playing behind other
windows would keep the lower latency (not built). On PRE (2026-10-26, same clips, 60 fps) the
sound was +20 to +29 ms from HLAE's with the same -270 ms, so one offset fits both builds on this
PC; other PCs' waveOut latency is unmeasured (#646). OBS's sound sat about 14 dB below HLAE's
sound.wav (mean -24..-26 dB against -10..-12 dB).

**OBS ignores a change of the offset away from 0 while the sound plays (#1385).** OBS re-times a
source's sound to a new sync offset only when the old one was nonzero
(`libobs/obs-source.c`, `source_output_audio_data`, OBS 33.0.1). From 0 it keeps adding the sound straight after what it had, at the old
time, until the stream next breaks, and only then does the new offset apply. So 0 to -270 set while
the game plays left the sound ~280 ms late, or flipped between late and in sync within one take; that
is what a test harness that switched the offset between 0 and -270 during a launch measured. Studio
sets the offset in two steps when it is 0 (-1 first, then -270, `obs::audio_sync`), which works while
the sound plays too. Measured 2026-11-15, 0.8 s pieces of HLAE takes found in the OBS files
(`ktps8w9-stealth_gskill_rr2_h1`, Brain account, this PC):

| Offset, and how it was set | PRE | POST |
|---|---|---|
| 0 | +254 to +296 ms | +258 to +321 ms |
| -270, set while no game ran (Studio's order) | +8 to +35 ms | -12 to +36 ms |
| -270, set from 0 while the game played | +271 to +293 ms (ignored) | +265 to +300 ms (ignored) |
| -270, set from 0 through -1 while the game played | +2 to +35 ms | -3 to +28 ms |

OBS also has to buffer at least the offset's worth of sound; with the offset in place when the sound
starts it grows its buffering on its own (298 ms, logged as "adding 298 milliseconds of audio
buffering"). The game's `_snd_mixahead` (0.1 s by default) is about 50 ms of the latency: at 0.05 the
sound was ~220 ms late with no offset.

**`stopsound` at the record start** (`sys_record_start`) left ~250 ms of silence one second into
every OBS clip. OBS mode no longer sends it there; the `AUDIO_SYNC` one, which clears the
fast-forward's sound just before OBS starts, stays.

**240 fps does not hold** at 2560x1440 with Simple mode's encoder preset: OBS output about half the
frames it drew and reported 95-98% skipped "due to encoding lag". HLAE's 300 fps and its
blend-to-motion-blur use stay HLAE-only.

**120 fps was at Simple mode's encoder limit, not safely inside it** (fixed by #1060, next
section). It held in one POST run (above) and
dropped 12% in the next; on 2026-10-26 evening it dropped 32-95% per clip in five more runs, on
PRE and POST alike, with `fps_max` at 120 or 240 (so not the game's rate). NVENC sat at 99% the
whole time. Simple mode's recording encoder is fixed at p5, `hq` tuning, quarter-resolution
two-pass, 8-frame lookahead and 2 B-frames; ffmpeg with those settings on PRE footage managed
136 fps on its own, so a game and OBS's own GPU work beside it leave nothing spare. The QP doesn't
help (153-163 fps at QP 16-23, same preset). **60 fps held on PRE**: no skipped frames, 0-0.4% of
frames repeated with the game moving.

### Encoder and quality (2026-10-27, #1060)

Same PC, OBS **33.0.0** (the runs above were 32.2.2), POST, the same three clips, game behind other
windows, OBS Capture FPS 120, `fps_max` 240.

**What was slow.** Simple mode sets only the rate control, profile and QP; everything else is
`obs-nvenc`'s default: preset P5, quarter-resolution two-pass, 8 frames of lookahead, 2 B-frames.
Encoding 720 frames of 1440p from memory with ffmpeg on the same NVENC, nothing else running, that
setup managed **119 fps**; the same QP with preset P4, single pass, no lookahead and no B-frames
**244 fps**, at the same quality. Presets P1-P3 were faster still (291-335 fps) for no change in
quality at this QP, P4 leaves the most quality per bit of the fast ones.

**Live, OBS's own log and nvidia-smi** (NVENC busy % while recording, average/peak):

| OBS Quality | Frames skipped (encoding lag) | Frames missed (rendering lag) | NVENC | GPU 3D | Size, MB per minute |
|---|---|---|---|---|---|
| OBS's own (Simple, before) | 0 this time; 32-95% per clip in five runs on 32.2.2 | 0 | **96% / 100%** | 39% | 2,880-3,340 |
| Small (QP 20) | 0 | 0 | 56% / 72% | 40% | 1,590-1,900 |
| Standard (QP 16), two runs | 0 | 0 | 57% / 75% | 40% | 2,770-3,170 |
| High (QP 12) | 0 | 0 | 64% / 94% | 39% | 4,170-4,740 |
| Max (4:4:4, QP 12) | 2-5 per clip, all before the first written frame (no gaps in the file) | 0 | 55% / 79% | 48% | 5,030-5,720 |
| Standard, `fps_max` 120 | 0 | 0 | 67% / 83% | 29% | as Standard |
| Max, `fps_max` 120 | 0-5 per clip, as above | 0 | 61% / 77% | 36% | as Max |
| Standard, game **in front** | 0 | 0 | 57% / 69% | 41% | as Standard |

Every take ran at 119.9-120.0 fps from first frame to last. The sizes are bigger than ffmpeg's on
the HLAE reference clip (1.2 GB a minute at QP 16) because these clips are BAR fire fights.

**Quality**, offline against HLAE's lossless frames of the same 6 s (an HLAE utvideo take at
2560x1440 resampled to 120 fps, converted the way OBS converts: NV12, Rec. 709, limited range):

| Setup | Encoder fps (ffmpeg) | VMAF | VMAF, worst 1% of frames | PSNR in RGB |
|---|---|---|---|---|
| OBS's own Simple HQ | 119 | 99.67 | 96.31 | 37.59 |
| Small: H.264 QP 20 | 247 | 99.42 | 95.47 | 37.06 |
| Standard: H.264 QP 16 | 244 | 99.79 | 96.76 | 37.66 |
| High: H.264 QP 12 | 236 | 99.89 | 97.46 | 38.08 |
| H.264 QP 8 | 224 | 99.90 | 97.46 | 38.30 |
| Max: H.264 4:4:4 QP 12 | 172 | 99.86 | 97.19 | **41.98** |
| H.264 lossless (4:2:0) | 309 | 99.96 | 98.32 | 38.53 |
| HEVC QP 16 / 12 | 229 / 226 | 99.74 / 99.87 | 96.43 / 97.19 | 37.63 / 37.96 |
| HEVC 4:4:4 QP 12 | 164 | 99.83 | 96.93 | 42.47 |

- **4:2:0 is the ceiling, not the QP.** Even lossless 4:2:0 stops at 38.5 dB in RGB, because
  colour is stored at half resolution: red kill-feed names lose saturation and their edges in every
  4:2:0 choice, and only 4:4:4 matches HLAE's (stills in `local\review-images\obs-encoder\`,
  not in the repo). Below QP 12 a 4:2:0 file only grows.
- **HEVC buys nothing here.** At these quantisers NVENC's HEVC made the same size file at the same
  quality as H.264, slightly slower, so every choice is H.264. The RTX 3070 Ti has no AV1 encoder
  (OBS's log: "AV1 supported: false").
- **Max goes through OBS's slower path.** `obs-nvenc` encodes I444 from system memory, not from a
  GPU texture, so OBS converts and copies each frame (GPU 3D up about 8 points). It held 120 fps;
  its few skipped frames fall before recording starts. Some editors can't open 4:4:4 H.264; Studio's
  render step (FFmpeg to ProRes) can.
- **Colour range.** OBS's defaults (Rec. 709, limited range) are what an editor assumes of an H.264
  file; full range in a file read as limited crushes the blacks GoldSrc's dark maps live in, and the
  other way round washes them out. Studio sets them on every connect.

**Other things tried** for the frame drops, one at a time:

- **Game Capture's capture method.** OBS's log shows `gl shared texture capture successful` for
  hl.exe, with and without HLAE: the fast GPU-to-GPU path, not the slow CPU copy (`shmem`).
- **`fps_max` 120 instead of 240** lowered GPU 3D load by about 10 points and made no difference to
  OBS (0 skipped either way). Kept at twice OBS's rate for the frame pacing measured in #645.
- **Game in front vs behind** (`ds_capture_stay_behind`): no difference (table above).
- **Not changed**, for want of an effect to fix once the encoder was: running OBS as administrator
  (it raises OBS's GPU priority, the usual fix for *rendering* lag, of which there was none), OBS's
  process priority, Game Capture's frame-rate limit. Windows Game Mode is off on this PC;
  hardware-accelerated GPU scheduling is at the driver's default (no `HwSchMode` value).

**Does the hook DLL cost OBS anything?** POST, game in front, OBS Standard, the first 60 s of
`ktps8w8-stealth_ih_saints_h1_p3` (a POV demo; 466 s, 42,399 frames), launched three ways:
(a) HLAE + the hook DLL, as Studio does; (b) HLAE alone; (c) plain hl.exe.

| | (a) HLAE + hook | (b) HLAE only | (c) plain hl.exe |
|---|---|---|---|
| `timedemo`, uncapped (whole demo, average fps) | 231.3, 232.4, 233.1 | 237.8 | 238.2, 238.1, 238.2 |
| (a) with `ds_hd_enabled 0` | 237.9 | | |
| (a) with `ds_sound_restore_gunshots 0` / `ds_hud_show_scope 0` | 233.1 / 232.9 (no change) | | |
| OBS recording, `fps_max` 240: skipped / missed frames | 0 / 0 | 0 / 0 | 0 / 0 |
| same: NVENC, GPU 3D | 66%, 33% | 66%, 33% | 67%, 33% |
| OBS recording, `fps_max` 1000: skipped / missed | 0 / 0 | 1 / 1 of 7,356 | 0 / 0 |

The game is CPU-bound near 238 fps at 1440p on this PC (one core busy, the GPU about a third). The
hook costs about 2.5% of uncapped frame rate (0.1 ms a frame), and all of it is HD textures: with
`ds_hd_enabled 0` the hook's run matches plain hl.exe. None of it reaches OBS: the encoder and the
GPU are equally busy in all three, and none dropped frames. A frame-time 1% low wasn't measured:
PresentMon needs administrator rights (ETW), and only `timedemo`'s average is available without the
hook.

**OBS Game Capture records the game behind other windows**: its frames match HLAE's of the same
moment. A minimised game is parked off-screen by `ds_capture_stay_behind`, and OBS records that too:
one 10 s clip each way on the pre-Anniversary build (2026-12-29) gave 662 frames at 1280x720 both
behind other windows and minimised 4 s after the start. The minimised one holds a still picture
for 0.28 s at 1.8 s into the recording, the other doesn't; one run each, so the cause isn't known.

**The stall watchdog fired live**: `ds_capture_batch stop` plus `disconnect` mid-clip, then 5 min 0 s
without a marker; the game ended, OBS stopped and the take was kept (5 min long, 0.5 GB: a still
menu costs little at constant QP). A plain `disconnect` doesn't stall a seeking batch at all: the
hook moves on to the next clip, the missed `STOP_RECORD` closes the take at the next `AUDIO_SYNC`,
and OBS ignored the `StartRecord` sent right after that stop (now sent again once).

**A start sent while OBS is still finishing the last recording is ignored, and `GetRecordStatus`
says "recording" meanwhile (#2027).** obs-websocket's `StartRecord` refuses only while the
frontend's recording flag is up, and that drops at `OUTPUT_STOPPED`; OBS's own start then returns
silently while the output is still active, and `GetRecordStatus` reads that output's
`outputActive`. With the encoder behind (28% of frames skipped), the output stayed active 2 s past
`OUTPUT_STOPPED` (4.5 s after `StopRecord`): a start 0.36 s after the stop was dropped, the status
check counted the last clip's output as this one's, and the clip's take folder stayed empty; its
`StopRecord` got code 501 (not recording). Measured on OBS 33.0.3 with obs-websocket 5.7.6. So
`start_record` first waits, up to 10 s and checking Cancel before every ask, until
`GetRecordStatus` says not recording, and logs a wait of 250 ms or more (on a machine keeping up
every start waits one 50 ms poll). Only then does it send `SetRecordDirectory`: OBS refuses a new
folder (code 500) while a recording runs, and with a recording started in OBS by hand between clips
(seen live on POST, 2026-12-16, PR #2055's step 10) that refusal used to skip every later clip with the batch playing on. A
wait that runs out ends the batch, naming both causes OBS's status can't tell apart: an encoder far
behind, or a recording nobody stopped. Seen live on the same run: a `StartRecord` sent 89 ms after
`Recording Stop`, with the output still active, was answered with success and ignored. When OBS
refuses the very first status request the wait can't tell, and the start goes ahead (a refused
`SetRecordDirectory` then skips the clip, as before the wait); a refused request after OBS has
answered "recording" counts as still recording, so the wait runs on to its timeout. A batch's own
start gives a recording 3 s to finish before refusing it as "already recording", since the last
batch's final clip can still be stopping, and logs that wait from 250 ms; Cancel pressed during it
ends the batch as a cancel. If a later OBS reports the output inactive
while a start would still be ignored, the old loss comes back with only the 750 ms resend as a
net, and the take check below keeps such a clip from being counted captured. The take check
after a batch counts a take captured only when a file is under its folder, not the empty
`take0000\all` folder OBS mode makes before a start. A clip whose start did not happen (its folder
could not be made, or OBS's start failed) is not captured whatever its folder holds, and Last
Batch shows it as Missing. After a catch-up, which reports in its toast and the activity log
rather than on Last Batch, the clip stays uncaptured and its highlight stays ticked (#2271).

**OBS's own boxes come to the front**: "Failed to start recording" (above) and "New update
available" when OBS starts with update checks on (OBS Settings → General). Studio's Launch OBS, and
its automatic start before a batch, pass `--disable-updater`, so an OBS Studio starts never shows
the second; an OBS started any other way still can.

---

## Measured against a live OBS, 2026-08-28

Run with `native/src/bin/probe_obs.rs` against **OBS 32.2.2 / obs-websocket 5.7.4**. Everything in
this section is measurement, not expectation.

**Every request this design needs exists**, including both that were open questions:

| request | | |
|---|---|---|
| `StartRecord` / `StopRecord` / `GetRecordStatus` | YES | the core loop |
| `GetRecordDirectory` / `GetVideoSettings` | YES | preflight |
| **`SetRecordDirectory`** | **YES** | so Option A's per-block export-pool routing is possible |
| **`SplitRecordFile`** | **YES** | so Option B exists as a contingency |
| `GetSceneList` / `GetSceneItemList` / `GetInputList` / `GetInputSettings` / `GetSceneCollectionList` | YES | the scene picker is buildable |
| `SetVideoSettings` / `GetProfileList` / `SetCurrentProfile` / `CreateProfile` | YES | see "Video settings" below |

**Start latency: 59–69 ms**, measured twice — the gap from `StartRecord` to
`RecordStateChanged: OBS_WEBSOCKET_OUTPUT_STARTED`, which is when frames actually begin. The
pre-roll budget is `AUDIO_RESYNC_SECONDS` = 2.0s, so this fits roughly thirty times over.
**Option A's timing holds, and Option B's only real advantage disappears** — it stays a contingency
and should not ship as a second user-facing mode.

**Stop to file finalised: ~1.065 s**, also measured twice. HLAE's `MIN_TAKE_SEPARATION_SECONDS` is
**0.5 s** (HLAE finalises a take in about 0.28 s, #9), so OBS needs about twice the gap the HLAE path
guarantees between one take's stop and the next one's start. That is why the OBS path has its own,
`OBS_TAKE_SEPARATION_SECONDS`.

**The container was MP4**, not the MKV this document assumed OBS defaults to. Both need handling, or
the setting needs pinning — see the open question on containers.

### The console log carries the signal — measured over a 17-block batch

Run with `probe_obs log` against a real capture: `capture_fps` 120, 1280x720, `ffmpeg_capture` off
and **Separate HUD on**, so HLAE was writing three BMP sequences throughout. That is the heaviest
I/O configuration the pipeline has, which makes it the right test rather than a lucky one.

**Markers reach `qconsole.log` with per-frame granularity.** Commands the pipeline schedules one tick
apart — `SPEED_FLUSH` after `CUSTOM_CMD1_BEFORE`, `CUSTOM_CMD2_AFTER` after `STOP_RECORD` — arrived
**21–40 ms** apart in all 17 blocks. Nothing accumulated, nothing flushed late, and no marker was
ever missing. **`qconsole.log` is a viable signalling channel and the `screenshot` fallback is not
needed.**

The three speed regimes separate cleanly, which is the control that says the numbers are real:

| phase | measured rate |
|---|---|
| fast-forward (`host_framerate 0.05`) | ~5,400 ticks/s |
| pre-roll, settled (`host_framerate 0`) | ~474 ticks/s — real time |
| recorded window (`mirv_recordmovie`) | ~355 ticks/s |

The demo ran at **474 ticks per second**, confirmed independently: `pre_roll_seconds` was 5.0 and
`SPEED_FLUSH`→`START_RECORD` measured 2370 ticks in every block, which is exactly 5.0 x 474.

**Demo time tracks wall clock at `host_framerate 0`, with jitter.** The `AUDIO_SYNC`→`START_RECORD`
span is 1.0s of demo time by construction; across the 15 blocks that got a full lead it measured a
**mean of 1.010s wall-clock, σ ≈ 0.14s, range 0.866–1.194s**. No systematic bias — an earlier
single-sample reading of "13% short" was simply one draw from that spread — but the jitter is real,
and it is why the stop is now driven by an echo rather than a timer.

**The early pre-roll is not yet real time.** `SPEED_FLUSH`→`AUDIO_SYNC` is 4.0s of demo time and
consistently measured shorter in wall-clock (~2.8–3.7s). Whatever the mechanism, the engine has not
settled immediately after leaving fast-forward, and it has by `AUDIO_SYNC`. That is what decides the
trigger point in Option A.

### The hook question: answered, both halves

With the HLAE-launched game running, `hl.exe` had **both** hooks loaded at once:

    AfxHookGoldSrc.dll      HLAE's hook
    graphics-hook32.dll     OBS Game Capture's hook
    OPENGL32.dll            the API both are hooking

So OBS Game Capture injects successfully into an HLAE-injected GoldSrc process, and the game stays
alive and responsive. That retires the *crash* form of the risk.

**And the frames arrive.** A 6-second probe recording taken while that process was rendering came
back with **no black frames at all** (`blackdetect d=0.05 pic_th=0.98`), 179 frames across 5.967s at
30fps — no drops — and an extracted frame is the Day of Defeat menu in colour. Two hooks on the same
OpenGL buffer swap do not fight.

**So Game Capture is viable and Window Capture is not needed as a fallback.** This was the largest
risk in the document and it is now closed on evidence rather than on the absence of a crash.

**A caution worth keeping, because it cost two rounds of analysis.** A Game Capture source whose
target process has exited records black into a file that is valid in every other respect — right
resolution, right frame rate, right duration, sometimes real audio from another source. Two probe
recordings were wasted that way before the cause was understood, and the second one looked exactly
like a hook collision. dod-studio owns the game's lifecycle, and at the time *any* rebuild of the
workspace while `tauri dev` was watching took `hl.exe` down with it — including a `git checkout` that
touches `Cargo.toml` (a dev build now starts the game outside cargo's job, so it survives, #545). The
game having been launched earlier in a session is not evidence that it is running now, which is why
`probe_obs` checks and says so.

---

## The one fact everything else follows from

`mirv_recordmovie` does not capture in real time. It pins the engine's timestep to
`1 / mirv_movie_fps` and renders **every** step regardless of wall-clock, so a 40-second clip at 120
fps takes as long as the machine needs and comes out frame-exact every time. The same demo captured
twice is byte-identical.

OBS captures a window in real time. It takes whatever the screen actually showed.

That single difference decides the shape of the whole feature:

| | HLAE (`mirv_recordmovie`) | OBS |
|---|---|---|
| engine timing during a clip | `host_framerate` pinned to `1/fps` | `host_framerate 0` — real time |
| wall-clock per clip | `capture_fps / achieved render fps` — **measured 1.34x real time** at 120fps | exactly the clip's duration, always |
| high FPS / slow motion | the point of the path | not possible |
| dropped frames | impossible by construction | whatever the machine drops |
| determinism | byte-identical reruns | no |
| audio | separate `sound.wav`, muxed later | in the file already |
| output | thousands of BMPs, or one lossless video | one finished, playable file |
| render pass | required | optional (see below) |

**What OBS actually buys — corrected 2026-08-28 by measuring a real batch.** The original claim here
was wall-clock, and that is mostly wrong.

A 17-block batch at `capture_fps` 120, 1280x720, with Separate HUD on (three BMP streams), recorded
**309s of demo time in 413s of wall-clock — 1.34x real time**. OBS is fixed at 1.0x by definition,
so it would have saved about 104s out of the 569s the whole capture phase took: **roughly 18%**.

HLAE's wall-clock cost is `capture_fps / achieved render fps`, and that machine achieved **~90 fps
while writing three BMP streams** at 720p. So on *that* machine, at `capture_fps` 60, HLAE would run
at ~0.67x real time — faster than OBS could ever be, since OBS cannot capture quicker than the clip
plays.

> **The break-even is `capture_fps` = achieved render fps, and it moves with the machine.**

**Which is the part that generalises, and the 1.34x figure is not.** The machine measured here is
high-end; 1.34x is close to the best case for HLAE, so **that measurement is a lower bound on OBS's
wall-clock advantage, not a typical one**. Work the formula for a weaker machine and it inverts:

| achieved render fps | HLAE at `capture_fps` 60 | HLAE at `capture_fps` 120 |
|---|---|---|
| ~90 (measured here) | 0.67x — HLAE wins | 1.34x — OBS saves ~25% |
| ~45 | 1.33x — OBS saves ~25% | 2.7x — OBS saves ~63% |
| ~30 | 2.0x — OBS saves ~50% | 4.0x — OBS saves ~75% |

So the speed pitch is real, just not for the person who measured it. **OBS saves the most time
exactly for the users with the least capable hardware** — which is plausibly the same audience that
wants the convenience option in the first place.

**And that cuts the other way too, which is the tension worth stating plainly.** A weak machine is
also the one that cannot render 60 fps in real time, so OBS drops frames there. The machines where
OBS saves the most wall-clock are the machines where OBS produces the worst output. That sharpens
the dropped-frames open question below from a nicety into the thing that decides whether this path
is usable for the people it most helps.

The durable advantages are elsewhere, and they are large:

- **Disk.** That same batch wrote on the order of **300 GB** of bitmaps (309s x 120fps x 3 streams x
  2.76 MB). The OBS equivalent is a few hundred megabytes. This is the reason `build_batch_queue`
  bin-packs across a pool of drives at all, and it is the difference between needing that machinery
  and not.
- **No render pass.** Audio is already muxed, so a finished, playable file exists the moment the
  clip ends.
- **Hardware encoding for free**, concurrent with capture rather than after it.

That is still a real pitch. On a strong machine it is a disk-and-simplicity pitch; on a weak one it
is a speed pitch as well, with a quality cost attached.


## How OBS gets driven

`obs-websocket` v5 ships inside OBS Studio 28 and later; there is no plugin to install. Default port
`4455`, optional password, JSON over WebSocket, SHA-256 challenge/salt handshake.

The requests this needs:

| request | why |
|---|---|
| `GetVersion` | preflight. Returns `obsVersion`, `rpcVersion` **and `availableRequests`** — which is how to feature-detect the optional requests below rather than version-sniffing. |
| `GetRecordStatus` | `outputActive`, `outputDuration`, `outputBytes`. Per-block verification, and the answer to "is OBS already recording something else". |
| `StartRecord` / `StopRecord` | `StopRecord` returns `outputPath` — the artefact's location, which is what take verification keys off instead of a take folder. |
| `RecordStateChanged` (event) | `OBS_WEBSOCKET_OUTPUT_STARTED` / `STOPPED`, with `outputPath` on stop. Preferable to polling: it reports the moment recording *actually* began, which is not the moment `StartRecord` returned. |
| `GetRecordDirectory` | where files will land, for the preflight report and the disk check. |
| `SetRecordDirectory` | **confirmed present** — per-block export routing without a cross-drive copy. |
| `SplitRecordFile` | **confirmed present** — the basis of Option B below. Per-container support still unchecked. |
| `GetSceneList`, `GetCurrentProgramScene`, `GetSceneItemList`, `GetInputList`, `GetInputSettings` | read-only scene inspection for the preflight. |
| `GetVideoSettings` | canvas/output resolution and `fpsNumerator`/`fpsDenominator` — the number that replaces `mirv_movie_fps` in `take_meta`. |

The client is `native/src/obs/client.rs` (the "no WebSocket client in the workspace" paragraph that
used to stand here, from before it was built, is in the archive).

---


### The channel: the console log is already tick-accurate telemetry

`build_safe_echos` already writes an echo at every stage boundary of every block:

    [dod-studio] SPEED_FLUSH - Tick 41250
    [dod-studio] AUDIO_SYNC - Tick 41350
    [dod-studio] START_RECORD - Tick 41450
    [dod-studio] STOP_RECORD - Tick 44950
    [dod-studio] FAST_FORWARD - Tick 45150

plus a `BREADCRUMB` every `BREADCRUMB_INTERVAL_TICKS`. With `-condebug` — **which
`build_hlae_process` passes on every launch, with no way to turn it off**
(`native/src/patch/types.rs`) — these land in `qconsole.log` beside `hl.exe`, a
file the app already knows about and deletes (`shared::paths::remove_console_log`).

So the signalling channel exists, is tick-accurate, needs no new engine commands, and costs the
capture nothing. **The app has simply never read it.**

The alternative the issue proposed — reusing the `DOD_STUDIO_EXIT_TRIGGER` trick, i.e.
`mirv_movie_filename X; mirv_recordmovie_start; mirv_recordmovie_stop` to make a folder appear —
works, but should be rejected here: it starts a real HLAE recording for an instant, which yanks
`host_framerate` to `1/mirv_movie_fps` and back. That is a visible hitch landing *precisely* at the
first frame of the clip, and under direct-to-video it also spawns an FFmpeg process per block.

**Measured, and the answer is good: 21–40 ms per marker**, across 17 blocks, with HLAE writing three
BMP streams at 120fps throughout. GoldSrc's debug log does flush per line. See "The console log
carries the signal" above.

*(A `screenshot`-based marker was the fallback had the log turned out to be buffered — a console
command with a filesystem side effect, inside the 64-byte `ConsoleCommand` field, costing one frame rather than a
`host_framerate` yank. It is not needed and is recorded here only so the option is not re-derived.)*

### Option A (recommended): drive both ends off the echoes

**Revised 2026-08-28 after measuring a real 17-block batch.** The original plan was to signal the
start and compute the stop by timer, because the log's latency was unknown and a timer avoided
depending on it twice. The measurement removed the reason: markers reach `qconsole.log` in
**21–40 ms**, so there is nothing to avoid.

1. Tail `qconsole.log`. On **`AUDIO_SYNC`** for block *i*, send `StartRecord`.
2. Wait for `RecordStateChanged: STARTED`.
3. On **`STOP_RECORD`** for block *i*, send `StopRecord`.
4. `StopRecord` returns `outputPath`.

Block *i* is the next one of the plan, moved up by the markers that say where the batch is
(`DEMO_START`, `NEXT_CLIP`, and the hook's word that it skipped a demo): a demo the game skips, or
that stops early, sends no `AUDIO_SYNC` for the clips it had left, so a plain count would record every
later clip into an earlier clip's folder (`native/src/obs/take_folders.rs`).

Three properties make this work, and two of them are now measured rather than argued:

- **OBS's start latency fits the lead many times over.** `AUDIO_SYNC` fires
  `SOUND_FLUSH_LEAD_SECONDS` = 1.0s of demo time before the record start, measured at **1.010s mean
  wall-clock across 15 blocks**. OBS starts frames in **59–85 ms**. That is a ~14x margin.
- **`AUDIO_SYNC`, not `SPEED_FLUSH`, is the right trigger.** The full pre-roll was 5.0s in the
  measured batch, but its *early* portion does not run at real time — the engine is still settling
  out of fast-forward, and that span consistently measured shorter in wall-clock than its demo
  duration. By `AUDIO_SYNC` it has settled. Triggering there also means only ~1s of pre-roll head
  ends up in the file instead of five, so there is less to trim. The take's plan counts that head
  as video (`TakePlan::lead_secs`, read from the clip's own sound-flush and record-start ticks), so
  the Render tab's length and kill checks expect it rather than calling a good take a second long
  (#2357). Every OBS plan records its lead, a lead of zero included (a clip whose sound flush is
  clamped to its record start at the demo's first frame). A take whose plan was saved before that,
  with no lead recorded, is checked with the lead its saved settings give, the pre-roll up to a
  second (`take_plan::with_old_obs_lead`).
- **Stopping on the echo removes the design's one shaky assumption.** The timer needed demo time to
  track wall clock exactly. It does in the mean, but with **σ ≈ 0.14s** on a 1.0s span — and not
  every block gets the full lead (two of seventeen were clamped, at 454 and 81 ticks, where blocks
  chained or highlights merged). An echo-driven stop is self-correcting and needs none of that. Keep
  the computed duration as a **fallback timeout** for a missing echo, not as the primary mechanism.
- **Each clip is its own recording, so each clip can be routed independently.** With
  `SetRecordDirectory` between blocks, the multi-drive export pool the pipeline already bin-packs
  across keeps working on this path. Nothing else in this design preserves that.

Only the clip and its rolls are ever written, so the disk cost is the output and nothing else.

The cost is that the recording contains the pre-roll and post-roll as head and tail footage. See
"Does Render Studio still run" below — the user can simply trim it in their editor, which is why the
render pass stays *optional* here rather than becoming a requirement.

### The game waits for the recording (#1109)

The lead is a margin, not a guarantee: a slow OBS, a retried `StartRecord` or a clamped lead could
still start the file after the clip's first frame. So with the hook running the batch (one that
seeks), the batch file has a `ds_capture_batch wait_for_recording` line at every `AUDIO_SYNC`
(`runtime_batch`): the hook pauses the demo there and says `BATCH_WAITING_FOR_RECORDING` on the
events pipe, Studio starts OBS on the `AUDIO_SYNC` marker as before, and once `OUTPUT_STARTED` is in
it sends `ds_capture_batch recording` and the demo plays on. The lead-in then plays its full second
with OBS already recording, however slow the start was. The pause sits at the head of the file as a
still frame, inside the lead-in.

- **No go-ahead in 20 s** with Studio still there: the clip plays on (the answer was lost, or Studio's
  start is still running: it waits up to 10 s for OBS to finish the last recording, #2027, then
  gives a start 0.75 s and a retried one 15 s, about 26 s in all; the wait plus a first-try start
  stays under 20 s, and a later start is caught by the safety net below). **Studio gone** from the events pipe for 10 s: the
  batch ends, keeping its clips, as the space hold does (#885): without Studio nothing starts or
  stops OBS.
- **The safety net.** Studio holds the arrival of `OUTPUT_STARTED` against the arrival of the
  clip's `START_RECORD` marker, both stamped when read. A recording that started after the clip did
  (a hook DLL without the wait, a patched batch, a wait that timed out) is missing the clip's
  opening: the take is not counted as captured, Render While Capturing skips it, and Last Batch says
  by how many ms.

**Measured (#1109, 2026-10-30, POST and PRE, 120 fps, 1280x720, one m00cat demo, 27 clips in 10 batches):**

- **Cost:** the game waited 68-112 ms per clip (hook log; 79-87 ms on PRE), OBS's own start.
- **Demo clock:** the demo player's clock reads the same at the pause and at the resume (783.644 and
  783.644), and the takes are the same length with and without the wait (20.358 s both), so nothing
  is skipped or replayed.
- **Still frame:** none at the head of any take: OBS's first frame comes with the go-ahead, a few ms
  after `OUTPUT_STARTED`, so the file starts on the moving lead-in, a second ahead of the clip.
- **Sound:** the same four clips recorded with and without the wait line up within the run-to-run
  spread (picture against sound, take against take: -15 to -12 ms on POST, +8 to +19 ms on PRE;
  two runs both with the wait differ by up to ±14 ms), so the pause moves neither against the other.
- **Slow start:** with OBS's start held back 1.5 s, the game waited 1573-1584 ms and both takes
  were whole. Without the wait, the same start left both takes 589-605 ms late, and Last Batch
  marked them. Held back 25 s, the wait gave up at 20 s and the take was marked 4066 ms late.

## The output, and the recommendation that keeps the rest of the pipeline

OBS writes one file wherever its profile points, named by its own filename formatting. `StopRecord`
returns the authoritative path.

**Recommendation: fold it back into the take-folder shape.** After `StopRecord` returns, move the
file to `<block take_folder>/take0000/all/video.<ext>`. On the same volume that is a rename, i.e.
free. The block's `take_folder` is already computed at dispatch (`native/src/patch/builder/mod.rs`),
and `shared::paths::take_key` already matches across the `take0000` nesting.

The payoff is large and mostly consists of *not writing code*:

- `collect_image_folders` already admits a stream folder holding a video (`VIDEO_FILE`).
- `stream_video` / `avi_frame_count` already read frame counts out of the container for the progress
  bar — though `avi_frame_count` is AVI-specific, and OBS defaults to MKV. Either constrain the
  container or teach the scanner a second one *(unverified which is less bad)*.
- `renderer.rs` already has the video-input branch, and already omits `-framerate` for a video take
  because a video carries its own timing.
- Export-pool JIT drive routing, output naming (`{demo}_{take}_{stream}_{hash}.{ext}`) and the
  hash-suffixed uniqueness all keep working untouched.
- `take_key` keeps matching, so the capture side and Render Studio still agree about which take is
  which.

The alternative — leaving the file where OBS put it and teaching every downstream component a second
artefact shape — is strictly more work for a worse result.

### The one predicate change

`is_renderable_take` requires **a wav *and* a stream folder**. An OBS take has the video with audio
already inside it and no wav at all, so it fails. This is the single deliberate change, and its own
doc comment states the rule: *"Shared with the capture-side take verification so 'the capture
succeeded' and 'Render Studio can actually see it' can never silently disagree — if this predicate
changes, both sides change together."*

The shape wanted is a third admissible case: a stream folder holding a video **with an audio
stream**, no wav required. Testing for the audio stream rather than just relaxing the wav rule is
what stops a silently-muted OBS take being admitted as renderable — and unlike the frame-sequence
case, that check is cheap, because the container header carries it.

### Take verification gets *stronger*, not weaker

`take_folder_has_content` is deliberately loose — non-empty folder, ignoring our own metadata — so an
unanticipated HLAE layout degrades to a warning. The OBS path can do much better, because the app
knows things it has never known before:

- `GetRecordStatus` reported `outputActive` and a duration for that block.
- `StopRecord` named a file, and that file exists and is non-trivial.
- **The expected duration is known exactly** (the real-time property again), so the recorded duration
  can be asserted within tolerance.

That last check has no equivalent in the BMP path, and it catches precisely the failure this pipeline
keeps getting bitten by: output that exists, looks plausible, and is wrong. `VerifiedBlock` keeps
both tiers — `captured` becomes "OBS reported a file of about the right length", `renderable` stays
the shared predicate.

`take_meta` needs no structural change: it records the capture rate per take, and OBS's rate from
`GetVideoSettings` goes in the same field. A render follows that recorded rate (`take_meta::render_fps`).

---

## Render Studio and OBS takes: where it stands

The design for this (the "Does Render Studio still run?" reasoning, and the [#82](https://github.com/ccoventry/dod-studio/issues/82) scoping, closed) is in the archive.

**Scanner + render-path + skip landed 2026-08-28.** `scan_folder_background` now discovers an OBS
take via the shared `take_shape_is_renderable` predicate; `run_render_job` has a `RenderCodec::SourceCopy`
branch (surfaced in Render Studio as a per-job "Skip" toggle, offered only for an OBS-shaped clip)
that copies the OBS-written file straight into the export pool with no FFmpeg pass, and a plain
single-video-input branch for the "render" case when `wav_file` is `None`. **The trim itself did not
ship with this**: nothing on disk records how many seconds of pre-roll/post-roll head and tail an OBS
block actually has, so "render" currently re-encodes the whole clip (codec conversion, export-pool
routing, pipeline naming) without cutting the head/tail. That gap — and the capture-side metadata it
needs — is tracked separately as
[issue #84](https://github.com/ccoventry/dod-studio/issues/84).

---


## Audio: solved, and newly breakable

The genuine simplification. OBS records audio into the file, so the separate `sound.wav` and its mux
disappear, along with the FPS-mismatch class of bug that comes from the two being timed independently
(`docs/hlae_protocols.md`: the wav's duration is the frame count's cross-check — with one file there
is nothing to cross-check, because nothing can drift).

Three things it breaks that the existing path cannot:

1. **Desktop Audio captures the whole machine.** A Discord notification during a clip is in the clip.
   Application Audio Capture targeting `hl.exe` avoids this and is the right recommendation, with the
   caveat that it is a newer Windows capture method. *(Unverified against this setup.)*
2. **`stopsound` fires audibly.** In HLAE's modes `sys_record_start` is
   `mirv_recordmovie_start; stopsound`, and `sys_sound` fires a `stopsound` a second before it. Under
   OBS the recording is already running at the record start, and that `stopsound` left ~250 ms of
   silence in every clip (measured 2026-10-26), so OBS mode's `sys_record_start` is only an echo now.
   The `sys_sound` one stays: it clears the fast-forward's sound as OBS starts.
3. **Nothing enforces that audio was captured.** A muted source produces a perfectly valid file.
   Hence the audio-stream test in the predicate above. It doesn't catch silence: with the game behind
   other windows every clip was digital silence until OBS mode started the game with `-wavonly`
   (see "Standard settings, and OBS against HLAE").

---


## Every way a batch can end, and what stops OBS in each

Worked through 2026-08-28 after the first end-to-end test, because "the cancel button stops OBS" is
only one of the ways a batch stops. The question that matters for every row is the same: **does
anything survive to send `StopRecord`?** Where nothing does, OBS records until the drive fills.

| How it ends | What the engine sees | What stops OBS |
| --- | --- | --- |
| Cancel Batch | Cancel token → `taskkill` → break | `session.finish()`. Verified. |
| `quit` in console | hl.exe gone, no exit trigger | Same path, via the crash branch |
| ALT+F4 | Identical to `quit` | Same |
| End Process hl.exe | Identical to `quit` | Same |
| **`disconnect` in console** | **Nothing — hl.exe is alive and idle at the menu** (a seeking batch moves on to its next clip instead, measured 2026-10-26) | **Marker-silence watchdog**, fired live at 5 min 0 s |
| Demo fails to load, or ends early | Same as `disconnect` | Same watchdog |
| The hook refuses the batch file | `BATCH_PROBLEM` with no demo named, then the menu | The batch ends at once, with the hook's words as the reason |
| hl.exe freezes | Same as `disconnect` | Same watchdog |
| OBS closed or crashes during a batch | Requests start failing | One reconnect and one more try, at a clip's start and at its end, then abort the batch. The reconnect keeps trying for 10 s (`obs/reconnect.rs`): OBS's WebSocket server switched off and on in OBS's own window goes off only once Studio next uses the connection, and came back 4 s later (measured, #2585); the old connection is closed first, since OBS's server waits for that before it is off. A clip OBS still records after the reconnect is stopped then and counts as whole; one it no longer records is a partial take, and the batch goes on. A stop OBS did get has 6 s to finish first, more than the slowest measured (4.5 s, #2027), since a second one would cut it short; a second one OBS refuses means that the first is still finishing, and gets 10 s more. When the second one counts, the video runs on past its clip: the log says by how much, and the take's state keeps it (`ran_on_ms`), so the Render tab's take check doesn't warn about the length. Before the next clip records, OBS is set up again (profile, scene, sources, your sound muted), since one that closed comes back on whatever it last saved; when that can't be done (OBS streams, or refuses), the batch ends and says why. A crash when OBS is closed after a batch is OBS's own: see [OBS 32.1.x can crash when it is closed](#obs-321x-can-crash-when-it-is-closed-2351) |
| dod-studio panics | — | Nothing. `panic = "abort"`, no unwind, no `Drop` |
| dod-studio force-killed, or power cut | — | Nothing |

**`disconnect` was the real gap.** Every guard in the capture loop keys off hl.exe being gone or a
file appearing, and `disconnect` produces neither: the process sits happily at the menu while the
batch is over. The signal that was missing is the one already being written — `BREADCRUMB` fires
every 5000 ticks throughout playback regardless of blocks, so its *absence* is the stall.

The threshold cannot be derived from ticks. Demo ticks are frames, so the wall-clock spacing of a
breadcrumb interval depends on the fps the demo was recorded at, and **an unfocused game stops
fast-forwarding entirely** (see `docs/goldsrc_dod_quirks.md`), which stretches a gap of seconds into
minutes with nothing wrong. Hence a five-minute floor plus an adaptive term of three times the
longest gap the batch has already survived — a batch that has demonstrated a four-minute gap is not
stalled at five. Tripping it kills the game and loses the batch, so it is biased towards waiting too
long.

A seeking batch has no breadcrumbs: the hook echoes nothing between a clip's `START_RECORD` and its
`STOP_RECORD`. So while a clip records, its planned length (read from the batch file, in the demo's
own seconds) comes on top of that deadline, and doesn't widen it afterwards. A demo the hook skips
mid-clip ends that allowance too. A patched batch, which has the same check in every capture mode
since #434, has a breadcrumb twice a second inside its clips, so its allowance is one second of a
clip's frames at one frame every five seconds, whatever the clip's length; the game's word that the
demo stopped (`DEMO_DAMAGED`, `DEMO_ENTITY_LIMIT`, `DEMO_FORCED_HLTV`, `Host_EndGame:`,
`Host_Error:`) ends it. A loop that was away for over 30 s between two passes means that the PC
slept, and that time is not counted.
The hook's news about the game or a review (`GAME_FROZEN`,
`DEMO_DAMAGED`, `DEMO_ENTITY_LIMIT`, `DEMO_FORCED_HLTV`, `KILLFEED_LAYOUT`, `REVIEW_*`) is not
counted as a marker here, in any mode.

**The last two rows cannot be fixed on the way out.** Release builds set `panic = "abort"`, so a
panic runs no destructor, and a force-quit or a power cut runs nothing at all. From outside the
process all three are the same event: dod-studio is gone and OBS is still recording. So the recovery
is on the way *back in* — `obs::recover` asks OBS at start-up whether it is recording into a folder
shaped like `<take>/take0000/all`, which is a path only this app produces, and offers to stop it and
fold the file. Anything else is somebody's own recording and is left alone, and so is a clip that
another DoD Studio window is capturing now: its hold on OBS (`obs::borrowed`) tells, and ends with it
however it ended. Windows may let go of a dead Studio's hold late, so the check looks for up to 5 s.

That folded take is not the clip as planned: nobody stopped it at the clip's end. So the session
writes `dodstudio_obs_take.json` into the block folder while OBS records (`obs::take_state`), and
removes it at the stop; a late start (#1109), or a lead-in clearly off its second (for the kill
times, #2067), is kept in it after the stop. The next start's catch-up
(#20) reads it and counts neither take as captured. A stop that came late after a dropped connection
is kept in it too (`ran_on_ms`); that take is whole.

Two smaller ones found on the way:

- **An OBS killed mid-recording truncates a plain MP4 — it does not destroy it.** Measured on OBS
  32.2.2, 2026-08-28, against a real killed recording: the salvaged file played, decoded cleanly up
  to the moment OBS died (4.2s of an 11s block), and reported only `partial file` with one broken
  audio frame at the tail. The received wisdom that an unfinalised MP4 is a total loss did not hold
  here. MKV and the hybrid/fragmented MP4 variants still lose nothing at all, so preflight
  recommends them — but as a preference, not a rescue. `fold_into_take` keeps whatever container OBS
  wrote either way.
- **A salvaged block's reported duration is wall-clock, not file length.** 11.0s reported against a
  4.2s file, because the seconds between the failure happening and being noticed are counted but not
  recorded. `RecordedBlock::salvaged` marks these; anything comparing a duration must check it.
- **A salvaged take is a partial take (#2066).** Whenever `StopRecord` fails at a clip's end, the
  session writes `salvaged` into the take's `dodstudio_obs_take.json`, whether or not a file was
  found to fold, and tells the batch watching (`EngineEvent::ObsSalvaged`), since the fault that
  failed the stop (a full or vanished capture drive) can fail that write too. Until the stop has
  answered, the file still says `recording`, so a Studio that closes mid-stop leaves a take the
  catch-up names partial. The take check (`salvaged_obs_takes.rs`, for a watched batch and a caught-up one)
  then counts it neither captured nor renderable and leaves it on disk; Last Batch shows "OBS's stop
  failed at the clip's end: may be cut off", the end toast counts it, and Render While Capturing
  never renders (or deletes) it. A take OBS also started late is named by the late start, and the
  clip the batch's end cut by the end.
- **The clip the batch's end cut is a partial take on disk too (#2115).** Cancel, the game closing
  or an error mid-clip ends the batch with that clip's recording running; the session's last stop
  then succeeds and its state file reads whole. Only the batch's markers show the clip never
  reached its `STOP_RECORD`, so the take check (`clip_verdicts::mark_cut_short`, a caught-up
  batch's too) writes `cut_by_batch_end` into the take's state once it has found the clip.
- **A clip whose demo stops mid-clip is ended there.** No `STOP_RECORD` comes for it: the hook says
  that it skipped the demo (`BATCH_PROBLEM`) and loads the next. The session ends the recording at
  the first word of it: that skip, or the next demo's `DEMO_START`, `NEXT_CLIP` or trigger when no
  events pipe brought it. A skip of any other demo says nothing of this clip. The session
  writes `cut_by_demo_end` into the take's state: a partial take, which the batch's take check and a
  catch-up mark as not captured, also without the game's own summary of the clip.
- **A game freeze is kept there too.** OBS records the still window (#2388), and only the batch hears
  of it, so its end writes the longest freeze into the take's state (`frozen_ms`), one still going then
  included. A take the game came back in is still whole. The Render tab's take checks then blame a
  still picture on the freeze, not on the demo. Its video gets no kill times for VEGAS, also when
  Render While Capturing renders it before the batch's end: the kills after the freeze come later
  than planned by its length, and the state doesn't say where in the clip it was.
- **The Render tab reads the same file (#2110).** Its own Scan lists a partial take (late start,
  cut by the batch's or its demo's end, salvaged, or still `recording`) with a **Partial** mark and the reason
  (`obs::take_state::partial_take`, which looks in the block above the scan's `take0000`), and take
  cleanup ("After a clip is finished", making room) never removes it: only Delete Take does.
- **Automatic file splitting silently truncates a block.** `StopRecord` reports only the last piece,
  so everything before it is stranded under a name nothing downstream resolves. Preflight warns.

---


## OBS 32.1.x can crash when it is closed (#2351)

OBS 32.1.2 was seen crashing in its own shutdown when it was closed after an OBS-mode batch
(`c0000005` at `obs.dll!obs_enter_graphics+0xd`, from the `OBSBasicPreview` destructor while
`OBSBasic` is destroyed, after the log's `Freeing OBS context data`): its preview widget is
destroyed after its graphics are already shut down. The tests closed OBS with a plain
`taskkill /PID` (no `/F`), which asks its window to close, and saw it after every batch of a run.

From its stack, every frame of which is inside OBS, and from OBS's own issue
obsproject/obs-studio#13248, which OBS closed as fixed by its PR obsproject/obs-studio#13347, it
is OBS's bug rather than Studio's. Studio never closes OBS: at the end of a batch
`ObsSession::finish` only puts the user's scene, sound and profile back and drops the WebSocket
connection, and "Launch OBS" starts it and forgets it. Whether a normal close (OBS's X or its tray
menu) crashed 32.1.x too was not tested.

That fix is in OBS 32.2.0 *(unverified)*. The issue, its fix and the release it shipped in were
read on a mirror of OBS's source (obs-versions.com), not on OBS's own GitHub. OBS's own
[32.2 release notes](https://obsproject.com/blog/obs-studio-32-2-release-notes) say only "Fixed
some erroneous crashes during shutdown", and name no issue or PR.

OBS 33.0.3 closed cleanly after an OBS-mode batch all three ways, measured on one PC, 2026-12-29:
with its window's X, with Exit in its tray menu, and with the plain `taskkill /PID` that crashed
32.1.2.

What this means for a user: OBS 32.2.0 or later should not crash on close (checked on 33.0.3, not
on 32.2 itself). On 32.1.x the crash comes only when OBS is closed, after the batch has ended and
OBS has stopped recording; in the test runs the takes were already written, and OBS showed its
crash box. OBS started from Studio's "Launch OBS" button doesn't offer its updates (it passes
`--disable-updater`, #645), so check for one from OBS's Help menu or OBS's download page.

---


## Open questions

- ~~**`qconsole.log` flush cadence.**~~ **Answered 2026-08-28.** 21–40 ms across a real 17-block
  batch. The `screenshot` fallback is not needed and was never built.
- ~~**Frame pacing under real playback.**~~ **Measured 2026-10-26** (#645): 1.5-2.1% of frames
  repeated while the game moved with `fps_max` at OBS's rate, 0.07-0.37% with the game at twice the
  rate and vsync off, which OBS mode now sets. See "Standard settings, and OBS against HLAE".
- ~~**Which container.**~~ **Settled, and the worry was overstated.** A plain MP4 from an OBS killed
  mid-recording is *truncated, not destroyed*: measured, it played, decoded to the moment OBS died,
  and reported only `partial file` with one broken audio frame. So the container choice is a
  preference — MKV and the hybrid/fragmented variants lose nothing, plain MP4 loses the tail — not a
  correctness gate. What remains is that MP4 needs a second frame-count reader beside
  `avi_frame_count`, while Custom Output writing `utvideo` into an AVI reuses the existing one.
- ~~**Is `stopsound` still wanted in the record window**~~ **No** (2026-10-26): it left ~250 ms of
  silence at every clip's start, and OBS mode no longer sends it there.
- **What happens when the machine cannot keep up.** Partly measured 2026-10-26: at 240 fps, 2560x1440,
  OBS output about half its frames and reported 95-98% skipped for encoding lag, and Studio's
  per-block warning (`ObsSession::warn_if_frames_dropped`, over `GetStats`) fired for every block.
  A user-facing test is #646. Promoted from a nicety to the question that
  decides who this path is usable for — see the break-even table above: the machines where OBS saves
  the most wall-clock are the machines where OBS drops the most frames. Dropped frames are invisible
  in the output file's metadata: the duration is right and the frames are simply missing.
  `GetRecordStatus` does not report skipped frames; OBS's own stats do. Whether that is reachable
  over the WebSocket, and whether a batch should warn or refuse, is unanswered.
  Tracked partly by [#172](https://github.com/ccoventry/dod-studio/issues/172) ("live OBS drop rate").
- ~~**Whether OBS should be driven at all when it is already streaming.**~~ **Settled: it refuses.**
  `ObsSession::start` fails the batch on an active stream rather than warning, because the failure
  would be visible to the user's audience rather than to them. It refuses an already-running
  recording the same way.
- ~~**The stall watchdog is the one failure path never triggered live.**~~ **Fired live 2026-10-26**
  (#645): `ds_capture_batch stop` and `disconnect` mid-clip, 5 min 0 s later the game was ended and
  OBS stopped, the take kept.
- **Is `OBS_TAKE_SEPARATION_SECONDS` right at sane settings?** It is 2.0 s (> 1.065 s, tested in
  `native/src/obs/client.rs`); the HLAE-side `MIN_TAKE_SEPARATION_SECONDS` is measured at 0.5 s
  ([#9](https://github.com/ccoventry/dod-studio/issues/9)), and the OBS re-test at a sustainable
  frame rate is still open there.
- ~~**Measure wall-clock and disk against a real batch**~~ **Measured 2026-10-26**: 3 clips took
  6 min 6 s and 110 GB with HLAE (300 fps, utvideo) against 1 min 55 s and 3.3 GB with OBS (120 fps),
  before HLAE's render step.
- ~~**Does OBS 32.2.0 or later still crash on close?**~~ **No, on 33.0.3** (2026-12-29): see "OBS
  32.1.x can crash when it is closed" above.
