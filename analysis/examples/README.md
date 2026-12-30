# Demo stats probes

Measurement tools used to establish what match statistics can and cannot be
recovered from a Day of Defeat 1.3 demo file. They exist so the findings below
are reproducible rather than asserted.

These are `examples/`, so they are not part of any shipped binary. `cargo build`
ignores them; `cargo build --examples` and `cargo test` compile them.

A probe that unwraps starts with `#![allow(clippy::unwrap_used,
clippy::expect_used, reason = "...")]`: Clippy refuses both everywhere else
outside tests (#1179, `docs/coding_standards.md` section 4), and in a probe run
by hand a panic is its error report.

## The stats probes

The table covers the probes that measure what statistics a demo can yield.
Every other example is a one-off R&D tool, listed in the next section and
documented in its own `//!` header.

| Probe | Question it answers |
| --- | --- |
| `msg_probe` | What messages are on the wire, and how wide is each one? |
| `scoreboard_probe` | How much of a scoreboard can one demo produce? (exploratory, naive) |
| `batch_probe` | One TSV row of coverage metrics per demo, for corpus-wide sweeps |
| `hltv_probe` | Is this a true HLTV recording or a POV demo carrying director frames? |
| `reconcile_probe` | Do derived kill counts agree with the server's own frag counter? |
| `reconnect_probe` | What does a reconnect do to the server's score counters? |
| `capwindow_probe` | How far is a flag capture from the objective-score credits it earned? |
| `userinfo_times` | When did a player's name first reach the recording, and when did it change? |
| `seek_burst` | How much network data can a few seconds of a demo hold (the stepped seek's budget, #596)? |
| `objective_probe` | What does the analyzer report for captures, cap credits and cap blocks? |
| `cap_break_probe` | How long after a capper's death does the capture cancel, and how many breaks does that credit? (#192) |
| `capture_area_probe` | Which capture-area messages (`ClientAreas`, `PlayersIn`, `CurMarker`) does a demo carry, and about whom? (#1132) |
| `capture_area_timing_probe` | How often does `ClientAreas` repeat while the recorder stands in an area, and do `PlayersIn` drops line up with deaths well enough to tag kills? (#1132) |
| `flag_moment_probe` | Which capture won each round, how long before it and how near were the kills that led into it, and which kills kept the enemy from its last flag? (#1132) |
| `weapon_switch_probe` | Where does a player rapidly cycle weapons, on the demo's own clock? |
| `weapon_timeline_probe` | One player's held weapon, body and gait sequences (named), change by change, on the demo's clock (#1746). |
| `map_text_probe` | Which channel carries a map's on-screen text, and what does it say? |
| `round_restart_probe` | When does a demo start a new round (`RoundState`), and what led to it: a win, a clan match going live, a wait for players? |
| `voice_menu_probe` | When does a POV demo show a voice menu (`ShowMenu`) or open the command menu, on the viewdemo clock? |
| `hint_probe` | Where does a POV demo open DoD's auto-help hint panel (a flagged `HudText`, #286), on the viewdemo clock? `--all` lists every `HudText` |
| `duration_survey` | Over many demos: how long each plays (directory, frame times) against the server clock it starts and ends on, and where that clock steps back (a map change or reconnect) |
| `weapon_list_probe` | Which recorded weapon keys open the weapon-selection list in playback, and was it open on the recorder's screen (#1032)? |
| `svc_sound_probe` | Which carrier does a given sound arrive on, and does it name an entity? |
| `position_field_probe` | Which movement fields do entity/client deltas carry, and how often? (#448) |
| `kill_position_probe` | Does the entity replay agree with a naive one, and what does it cost? (#448) |
| `travel_probe` | Per player: distance walked, time followed and average speed over demos, and the analysis time with `RUNS` repeats (#448; `docs/position_data_in_demos.md`) |
| `position_data_survey` | Over many demos: field tables, origin refresh rate and step size, kill coverage POV vs HLTV, parse cost (#448; `docs/position_data_in_demos.md`) |
| `player_path` | Where is one player, frame by frame, over a highlight's frame range? CSV for a frag-movie editor to judge whether a jump cut stays in the same part of the map |

`weapon_switch_probe` exists because `goldsrc-hooks`' log cannot answer "where
in the demo was that?". Its clock counts from when the *client* loaded and
keeps running while playback is paused, so it has no fixed relationship to a
position in the file. This reads `entity_state_t::weaponmodel` — the same
replicated field the animation fix reads — off `frame.time`, which is the
demo's own, and prints bursts of rapid switching. Matching a burst's shape
against the log is how the two clocks get lined up; see the module doc.

Run any of them against a single demo:

    cargo run --release -p analysis --example msg_probe -- path/to/demo.dem

`batch_probe` is designed for sweeps. Drive it one process per demo so a file
that panics the parser cannot take down the run:

    for f in /path/to/demos/*.dem; do
      timeout 120 ./target/release/examples/batch_probe "$f" >> out.tsv
    done

## Other R&D probes

### Salvaging and bridging damaged demos (#15, #41, #58)

| Probe | What it does |
| --- | --- |
| `salvage_probe` | How much of a demo that DoD refuses to play is intact? |
| `salvage_demo` | Recovers the intact prefix of such a demo. |
| `resync_probe` | Is the material after a demo's corruption still intact? |
| `resync_validate` | Finds a resync point that is clean at the message layer. |
| `bridge_search` | Searches for a working bridge across a demo's damage. |
| `bridge_best` | Finds the best bridge and cuts in the right place. |
| `bridge_skip_probe` | Bridges damage by resuming a little after the resync point. |
| `bridge_ceiling` | Why a bridged demo parses far fewer frames than its bytes contain. |
| `graft_signon` | Repairs a damaged signon using another demo of the same match. |
| `same_recording_check` | Cross-checks whether two demo files are the same recording. |
| `stitch_probe` | Can two distant slices of a healthy demo be stitched into one file? |
| `reseq_probe` | Renumbers a stitched demo's tail so its delta sequence continues. |
| `trim_demo` | Trims a demo to its first N seconds, still valid. |
| `trim_survey_probe` | Where can a demo be cut without breaking delta continuity? |
| `event_rate` | Are events spread evenly through a recovered demo? |

### Snapshots, deltas and the writer (#224)

| Probe | What it does |
| --- | --- |
| `snapshot_check` | Does an injected snapshot hold as many entities as the stream expects? |
| `entset_probe` | How many entities does a snapshot describe, and how does the set evolve? |
| `entity0_encoding` | How a real `svc_packetentities` encodes entity 0 (world). |
| `index_encoding_survey` | Every entity-index encoding used across a demo's packets. |
| `flush_predict` | Predicts offline every entity packet the engine will throw away. |
| `old_base_probe` | Finds updates that name a packet the server no longer had, and what `viewdemo` builds from them, as it ships and with the hook's fix (`server_frames`). |
| `delta_rewrite_probe` | Can entity fields be rewritten and survive re-serialisation? |
| `delta_seq_probe` | Do the tail's deltas reference snapshots the client no longer has? |
| `reencode_diff` | Does a full re-encode change content, not just bit choices? |
| `reencode_value_diff` | Do a round-trip's values survive for the untouched tail? |
| `writer_fidelity` | Does dem's writer reproduce GoldSrc's real bytes? |
| `packet_entity_probe` | Peak packet-entity count against the engine limit that crashes playback. |
| `map_entity_probe` | Names the entities an HLTV demo puts on the wire, for trimming a map. |
| `packet_entity_trim` | Drops static entities from every snapshot so an HLTV demo fits the pre-Anniversary limit (#207). The R&D probe; Studio's own trim is `native::patch::entity_trim`. |

The repair itself (bridging every hole, the join snapshots, the entity counts)
is `analysis::repair`, run by `hl-demo-auditor --repair` and Studio (#15);
`multi_bridge`, `snapshot_inject` and `entity_count_fix` were its probes.
`repair_compare` compares two repaired builds of one demo.

### HLTV, spectating and weapons

| Probe | What it does |
| --- | --- |
| `director_probe` | What the HLTV director records, and whether target switching is in the stream (#206). |
| `iuser_probe` | Where the spectator target comes from during HLTV playback. |
| `gait_probe` | Which movement states are replicated for other players; can sprint be told apart? |
| `sprint_viewmodel_probe` | What DoD does to the first-person viewmodel while a player sprints. |
| `crosshair_pov_probe` | What the recording player was doing, as far as the crosshair rule cares (#310). |
| `crouch_eye_probe` | Camera and origin heights through a crouch: the POV recorder's per frame, every player's `usehull` and gait per snapshot (#1144). |
| `prone_crawl_probe` | Every frame's recorded view and every player's replicated origin, angles, hull and sequences, for laying a crawling player's own view beside the body pitch an HLTV camera is built from (#1892). |
| `screen_shake_probe` | Every `ScreenShake` in a POV demo and the recorded eye offset and roll around it: how much of a grenade's shake is in the recorded view (#910). |
| `shake_step_probe` | The recorded body, eye height, duck and shakes per frame over a stretch of the viewdemo clock; `--survey` counts stair steps and duck changes inside shakes, `--model` checks the client's stair smoothing worked out on every recorded frame against the recorded eye, `--hook` plays it as the hook does at given frame rates and counts its misses (`--playdemo` hands the frames over as `playdemo` does, `ALWAYS=1` counts the whole demo as one shake); `--log` places the renders a game's hook log holds on the recorded path (#1765); builds `goldsrc-hooks/src/stair_smoothing.rs` in, so it checks the hook's own code (#1745). |
| `forcehltv_pov_probe` | What a POV demo loses under `dem_forcehltv 1`, and when it holds another player (`FH_TRACK`) (#1452). |
| `pstatus_probe` | How many `PStatus` messages name the recorder and how many everyone else, per POV demo: the recorder's own are there, only the spawn before `record` is missing (#1566). |
| `pstatus_status_probe` | What `PStatus`'s status byte carries (always 0, a spawn, in 480 demos) and when grenade and rocket kills land after their killer's death and respawn: the bounds `kill.rs` puts a projectile kill in the life before with (#1591). |
| `projectile_throw_probe` | Can a grenade or rocket kill be linked to its projectile entity (its `owner` and first appearance, the throw), and does the life it was thrown in ever differ from `kill.rs`'s bounds? (`docs/goldsrc_projectile_kills.md`, #1620) |
| `entity_edit_probe` | Rewrite what a player does: swerve another player or the recorder, or give a player data for seconds before he first appears (`docs/goldsrc_demo_editing.md`, #1469). |
| `sandbag_probe` | A demo's model precache, spawn baselines and the entities around a window of the viewdemo clock, with model names, origins and render fields; `SB_VIEW=1` prints the recorder's view every 0.5 s. Showed a map's `env_model`s are never networked (the forcehltv sandbag case). |
| `hltv_sound_probe` | Are weapon-fire events present in an HLTV demo's raw stream? |
| `hltv_shot_gap_probe` | Detects fire events a recording dropped, from that recording alone. |
| `hltv_shot_evidence_probe` | Does a recording carry any trace of a shot whose fire event it dropped? |
| `weapon_anim_probe` | What the engine does to the first-person viewmodel, read out of a demo. |
| `pov_dry_fire_probe` | Around a POV recorder's shots: the recorded fire events, clip, buttons, `CurWeapon` and sounds (#1029). |
| `pov_dry_fire_survey` | How many of a POV recorder's shots have no recorded fire event, per weapon, and the arguments the rest carry (#1029). |
| `weapon_id_probe` | Tallies the weapon-ID byte of every `DeathMsg` across a folder of demos. |
| `statusicon_probe` | Every `StatusIcon` message: icon name, enable/disable, colour. |
| `statusvalue_probe` | Every `StatusValue` message, with the `viewdemo` window's timer. |
| `grenade_family_probe` | Which of a grenade viewmodel's two sequence families a throw uses. |
| `grenade_pinpull_tell_probe` | Does a demo carry any signal when a player pulls a pin? |
| `grenade_pov_timeline_probe` | What a player's own recording shows around a grenade throw. |
| `grenade_prime_probe` | Can a recording tell a primed grenade from a plain throw? |
| `grenade_timing_probe` | When a thrower's body animation changes, relative to the throw. |

### The analyzer cache

| Probe | What it does |
| --- | --- |
| `cache_migrate_probe` | Dry-runs the cache upgrades on a real cache, read-only: how many entries upgrade, why the rest need a parse, and whether an upgraded entry matches a fresh analysis. |

### Crash hunting and live-test aids

| Probe | What it does |
| --- | --- |
| `deathmsg_diag` | Raw `DeathMsg` messages in a time window, typed decode and bytes. |
| `find_chat_spot` | Locates a chat line's exact frame, time and sequence. |
| `find_crash_spot` | Dumps every kill/score event with frame index and time. |
| `injection_context` | Message-type sequence around a demo's injected join frame(s). |
| `inject_breadcrumbs` | Injects periodic `echo` commands so a tester can read a running timestamp. |
| `verify_curweapon` | Verifies the join's injected `CurWeapon` message landed, and what it names. |
| `tempentity_scan` | Every `SvcTempEntity` in a time window, by variant. |
| `patch_resource_url` | Replaces a demo's recorded `SvcResourceLocation` (download URL). |

### Demo protocols

| Probe | What it does |
| --- | --- |
| `protocol47_probe` | One line per demo in a folder: header, `svc_serverinfo` and `svc_version` protocols, the server build, the VAC byte, engine message ids, a delta-table signature, whether every frame re-encodes byte for byte, and what the analyzer reads. What showed protocol 47 differs from 48 only in those two numbers (#239; `docs/goldsrc_protocol_47.md`). |

## What they established

Measured across 624 demos — a mixed POV library plus 126 LAN HLTV recordings.

- **No headshots, ever.** `DeathMsg` was exactly 3 bytes in all 211,335
  instances. There is no hit group in the message, so headshot and
  headshot-rate columns cannot come from a demo.
- **No damage, and no assists.** Every one of the 126 true HLTV demos carried
  exactly one `Health` message — the proxy's own slot. POV demos average 168,
  but only for the recording player. Assists need damage attribution, so they
  fall with it.
- **Flag-capture credit needs two messages.** `CapMsg` named exactly one capper
  in all 26,476 captures, never two. Co-cappers appear as `ObjScore` increments
  in the *same frame*, 99.5% of the time, so no tolerance window is needed.
  About 20% of captures had at least one co-capper.
- **The analyzer's cap credits match the raw measurement.** `objective_probe`
  runs the real `Analysis` (#192), so its figures start at the match going
  live. Over the 52 HLTV demos in the local library: 2,103 captures, 22.3%
  multi-capper, 1.255 credits per capture, against `capwindow_probe`'s
  whole-file 2,140 captures, 22.1% and 1.252 on the same files. About 30% of
  timed capture attempts are cancelled (cap blocks).
- **Kill counts reconcile, once resets are handled.** Comparing a reset-aware
  derived count against the server's own frag counter over 6,567 player rows:
  75.3% agree exactly, 89.8% within one kill. Counting naively, without
  handling the match-start scoreboard wipe, drops that to 15%.
- **Reconnects restart the server's counters.** Reading the last value seen
  undercounts by 0.64% overall but loses up to 94 kills in a single demo;
  reading the highest value overcounts by 8.5%, because the peak predates the
  match-start wipe. Derived counts keyed on SteamID are immune to both.
- **`SvcDirector` is not an HLTV marker.** It appears in ordinary POV demos
  whenever an HLTV caster is spectating, and demo patchers inject it. `SvcHltv`
  is the reliable signal.
- **About 1% of demos will not parse.** Plan for a per-file failure path.
- **Map text is `HudText`, and only `HudText`.** Across all 36 demos in the
  local library, `svc_temp_entity`/`TE_TEXTMESSAGE` and `svc_centerprint` were
  carrying **nothing at all** — the two carriers #287 nominated first. Every
  map-authored line on screen arrived as the `HudText` user message: the
  round-result text from a `dod_score_ent`'s `message` keyvalue
  (`MAP_ALLIED_VICTORY2`, or a literal `"Allies take control over the
  village!"` on maps that skip the token), and the spawn-exit warning from an
  `env_message` (`MAP_SPAWN_WARNING`, four times in one anzio half). DoD's own
  clan-match prompts (`#Clan_allies_ready`) share the channel, so suppressing
  the channel wholesale is not the same thing as suppressing the map.
- **A map's own sounds never reach `EV_PlaySound`.** The two the mute requests
  ask about arrive on *different* engine messages, and neither is the event
  hook: a flag capture plays the `dod_control_point`'s `point_*_capsound`
  keyvalue as `svc_sound`, carrying that control point's entity index, while
  round-win music is an `ambient_generic` the map triggers, which arrives as
  `svc_spawnstaticsound` — the same message the map's placed ambience is
  registered with at signon, told apart only by *when* it appears. Measured
  across the demo library: win music lands in mid-demo frames and is absent
  from the halves that end without one, while placed ambience always sits in
  the first ~50 frames.
