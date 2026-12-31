# Capture-pipeline probes

One-off diagnostic and R&D tools written while building the patcher, the decal
flush, the BSP reader and the OBS capture path. They exist so the reasoning
behind those features is reproducible rather than remembered.

These are `examples/`, so they are not part of any shipped binary and are not
autodiscovered as extra targets. `cargo build` and `cargo test` ignore them;
`cargo build --examples` compiles them.

They used to live in `native/src/bin/`; `native/Cargo.toml` sets
`autobins = false` and lists the real binaries explicitly (see
[`../README.md`](../README.md)), so they are not built by every workspace build.

A probe that unwraps starts with `#![allow(clippy::unwrap_used,
clippy::expect_used, reason = "...")]`: Clippy refuses both everywhere else
outside tests (#1179, `docs/coding_standards.md` section 4), and in a probe run
by hand a panic is its error report.

## Running one

    cargo run --release -p native --example probe_decals -- path/to/demo.dem

## The probes

### Demo structure and frames

| Probe | Question it answers |
| --- | --- |
| `frame_inspector` | What frames are in this demo, in what order, at what ordinal? |
| `debug_cmds` | Which `ConsoleCommand` frames does a demo already carry? |
| `map_command_probe` | When does a POV demo replay the recorder's `+map`/`+mapzoom` presses, on the viewdemo clock? (#1441) |
| `stufftext_probe` | Which injected commands does the engine's demo command filter drop? Writes a demo for the in-game check (#679) |
| `schedule_timing_probe` | How close `ds_capture_schedule` runs a command to an injected frame: writes a demo with marker frames and the matching schedule file (#434) |
| `debug_scanner` | What does the highlight scanner see in this demo? |
| `game_dir_patch_probe` | Writes one patched copy whose header and svc_serverinfo name a given game folder, for the in-game check that a copy of DoD plays it (#402) |
| `check_ticks` | Do the batch queue's computed tick boundaries line up with the demo? |
| `demo_tickrate` | What frame rate was this demo actually recorded at? |
| `test_builder` | Does `build_batch_queue` produce a sane plan for this input? |
| `find_overlaps` | Which highlights are close enough to merge into one take? |
| `demo_integrity` | Which deltas in this demo decode against a frame the file doesn't have, and what if frames A..B were lost? Lists what `hl-demo-auditor --integrity` counts (#41) |
| `client_dll_hash_probe` | Which `client.dll` hash does each demo's server send, and what version is that? Counts per hash (#1542, `docs/dod_versions.md`) |
| `copy_scan_dump` | What does a queue scan say about these demos that tells two copies of one recording? JSON for `studio/scripts/copy_survey.mjs`, which prints how far apart the same kill is in two copies and in two different recordings (#1963) |
| `roster_survey` | What does Find by Player's fast read see in each demo of a list: type, map, length, players, recording key, server, spawn count and user ids, as one JSON line each, for a survey of which recordings are one match (#2119) |
| `same_match_survey` | Which recordings does Find by Player put in one match? Over folders, a list or `roster_survey`'s lines (default `DOD_ANALYSIS_DEMOS`, else the PRE install's `dod\`): every match with its files, servers and spawn counts, the user-id table and the near misses, all for the whole library grouped at once; `--list` for comparing two runs; `--per-player` groups each player's own search lists (default ticks, and every recording they are in) and counts the pairs the whole library holds together that their list keeps apart (#2119) |
| `recording_key_survey` | Which recording does each demo in a list hold, by Find by Player's key? Prints path, size and key, for a survey that checks trims and cuts share one and different recordings never do (#2075) |
| `demo_gaps` | Where does this demo's clock jump, where do its frames stop, which maps does it sign on to, and does a strict parse read it? A raw frame walk that gets past damage (#15) |

### HLTV and the director channel

| Probe | Question it answers |
| --- | --- |
| `diagnostic_hltv_director` | What `svc_director` commands does this HLTV demo carry? |
| `diagnostic_hltv_injector` | Does an injected director frame survive a round trip? |
| `inspect_reconnect` | What happens to entity state across a mid-demo reconnect? |
| `inspect_bewton`, `inspect_lenn` | Ad-hoc reads of two specific problem demos |

### Decals, geometry and visibility

| Probe | Question it answers |
| --- | --- |
| `probe_decals` | Where do decals land, and at what offsets from a surface? |
| `probe_flush_positions` | Which sweep positions does a demo actually resolve to? |
| `probe_visibility` | Is a candidate position genuinely hidden from the capture camera? |
| `probe_map_candidates` | Which maps in the library can serve a given demo? |
| `survey_decal_flush` | Corpus sweep: how many positions does each demo get? |
| `verify_decal_pipeline` | Does a flushed demo come out with frame ordinals intact? |
| `validate_bsp` | Does the BSP reader agree with coordinates the engine accepted? |
| `map_entity_trim` | Which entities can a map lose to get under `MAX_PACKET_ENTITIES`? |
| `capture_area_kills_probe` | Who stood in a capture area at each kill, from kill positions and the map's `dod_capture_area` brushes? (#1132) |

`map_entity_trim` is the one here that writes a file rather than only reporting.
It rewrites a `.bsp`'s entity lump to drop entities that never reach the wire,
for maps that blow the pre-Anniversary `MAX_PACKET_ENTITIES` limit of 256.

It cannot rescue a demo that is already broken. A demo's `SvcSpawnBaseline` is
frozen at record time, so the map loaded during playback has no say in it --
tested against the real `wsod25_grp3_h1_hltv.dem` at floors 235 and 215, both
of which crash identically to the untrimmed map. This only helps recordings
made *after* a trimmed map is deployed. See #207 for the original problem and
#231 for the fix that actually addresses it.

### Map sounds and text

| Probe | Question it answers |
| --- | --- |
| `mute_map_sounds` | What does this map play on a capture or a round win, and can it be silenced? |
| `hide_map_text` | What does this map put on screen, and can it be hidden? |
| `map_sound_table` | Which victory-music and capture-announcement names do all the installed maps use, and what fires each? The two lists behind `ds_sound_mute_victory_music` and `ds_sound_mute_flag_capture` (#284) |

The other one here that writes a file. It reads the sound names out of the
map's own entity lump -- `dod_control_point`'s `point_*_capsound` keyvalues,
and the `ambient_generic` the `dod_control_point_master` fires at round end --
and replaces the demo messages carrying them with `SvcNop`, the same move
`decal_strip` makes for decals.

`hide_map_text` is its counterpart for #287. The strings come from the same
lump -- `dod_score_ent`'s `message` for the round result, `env_message`'s for a
hint like anzio's mortar warning -- and the messages carrying them are nopped
the same way. Both carriers #287 first suspected, `TE_TEXTMESSAGE` and
`svc_centerprint`, turned out to carry nothing at all; the channel is `HudText`,
which DoD's own clan-match prompts share, so selecting by what the map declares
is what keeps those prompts alive.

`--list` stops after printing what it found, which answers "what would this map
lose?" without writing anything. See `native/src/patch/sound_mute.rs` and
`map_text.rs` for why the selection is structural rather than a name list, and
#284/#285/#287 for the measurements.

### The capture scanner

| Probe | Question it answers |
| --- | --- |
| `hltv_scan_probe` | Does the scanner's HLTV guard fire, and what would the scan find without it? |

Written for #247, which reports that HLTV demos cannot be captured because
`scanner.rs` rejects them at the header. It runs the scanner's own entry point
rather than describing it, then runs the same analysis the scanner would have
run next and reports the streaks its per-player loop would have walked.

The answer on this library: **the guard never fires.** It reads the first 512
bytes looking for the literal `"HLTV Proxy"`, and that string does not appear
anywhere in any of the 37 demos here -- not in the header, not in 54MB of
frames. Meanwhile eight of them are HLTV by the `analysis` crate's own
`SvcHltv` test, and all eight scan fine and produce 161-177 streaks each.

### Capture backends

| Probe | Question it answers |
| --- | --- |
| `probe_obs` | Does the obs-websocket v5 handshake and record cycle work end to end? |
| `drive_probe` | Is the drive under each path there, which volume is it, and how much is free? Run before and after unplugging a drive or dismounting a disk mounted in a folder, to see what a batch's drive watch sees (#2014). |

`probe_obs` carries its own copy of the v5 auth handshake. The production
implementation is `native/src/obs/client.rs`, which is where the pinned
handshake tests live — don't treat the copy here as authoritative.

### Child processes

| Probe | Question it answers |
| --- | --- |
| `combine_exit_probe` | Does a combine's FFmpeg end when the process that started it is killed (`taskkill /F`)? Runs one combine, as Studio's Combine does (#1496) |

### Performance

| Probe | Question it answers |
| --- | --- |
| `scan_mem_probe` | What does parsing demos N-at-a-time cost in peak memory? |
| `flush_stage_timing` | How long does the decal flush spend parsing, cleaning and writing one demo (#193)? |
| `render_threads_probe` | How much sooner does a long segmented render finish beside two short ones when each segment recounts its FFmpeg threads (#1512)? Synthetic 2560x1440 300 fps BMP takes of hard links; needs ~12 GB free for the long render and its segments. |
| `estimate_timing` | How long does the rescan estimate take on this cache at N threads (#1714)? Copy the cache with `robocopy /J` for a cold-disk figure. |

`scan_mem_probe` is what set `SCAN_CONCURRENCY` in
`scan_manager::scan_directory_impl`. It mirrors that loop's Phase 2 exactly,
so its numbers are the real thing rather than a model, and reads peak working
set from the OS rather than sampling. Over a 45-demo corpus (3.2GB, 72MB mean):
one worker peaks at 1529 MB, two at 2414 MB, four at 4574 MB, eight at 9157 MB
-- and eight is *slower* than four, which is what says the ceiling is memory
pressure rather than CPU.

### Studio pipes

| Probe | Question it answers |
| --- | --- |
| `analysis_server_probe` | Can the game's Highlights tab be tested against Studio's analysis pipe (#565) without the app? |

`cargo run -p native --release --example analysis_server_probe -- [seconds]`
(default 300 s).

### Hashing

| Probe | Question it answers |
| --- | --- |
| `hash_test` | What does `fnv1a_hash` return for a given demo header? |
