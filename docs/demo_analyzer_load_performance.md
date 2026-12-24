# Demo Analyzer Load Performance — Audit & Implementation Plan

Status: **Tiers 1a/1b/2/3 are done and on `dev`**: the on-disk analyzer cache, real
progress events, the dead-code removal and cache warm-up from the Capture scan,
plus later work: the scan warms the cache (#512), the decoded demo is freed off
the calling thread (#511), and older cache schema versions are swept (#510).
**Tier 5 (cheaper storage for decoded deltas) is done** (see "Tier 5: what was
built" below). **Tier 4 is done as far as it can go without losing data**
(see "Tier 4: what was built"): the capture-queue scan skips the demo's
sounds, but it cannot skip `SvcDeltaPacketEntities` / `SvcClientData`, the two
streams the plan named, because its rows read them. Both are tracked as
[GitHub issue #37](https://github.com/ccoventry/dod-studio/issues/37) (closed),
whose 2026-09-28 decision kept full decoding for the Demo Analyzer; the sound
skip has since become the default for every analysis (see "What the scan skips
instead: sounds"), and the rest of Tier 4 stays undone.

## Goal

Opening a demo in the Demo Analyzer (`studio/src/analyzer_pane.js` ->
`analyze_demo_full`) takes a few seconds. User wants it faster — ideally
instant, or at least <= 1s.

## Relationship to the "more player stats" work

Tier 4/5 (skip decoding message types the analyzer doesn't read, to save the
last big chunk of parse time) directly targets `SvcClientData` and
`SvcDeltaPacketEntities`, which carry per-tick position, velocity, angles,
health and ammo for every player and are the richest source of new stats. The
stats review that this was waiting on has partly happened: the objective and
flag data (#517, the Flags tab #593) came from other messages, but nothing
reads these two streams yet (`docs/demo_stats_feasibility.md`, #192). So
decide which fields the stats work wants before designing the skip, or risk
building an optimization you partly undo.

## The benchmark

`benchmark/src/main.rs` is a phase-attribution profiler for the real
`analyze_demo_full` path. Use it to reproduce every number below:

```
cargo build --release -p dod-benchmark
./target/release/dod-benchmark.exe ./local/demos          # or any folder of .dem files
./target/release/dod-benchmark.exe --without-sounds ./local/demos   # the scan's fast parse
```

## Measured baseline (release build, 4 demos, 52-89 MB each)

Taken before #511 and #512, so the drop row now runs off the calling thread and the scan path shares the parse. Re-measure before trusting a number for a new decision.

| Phase | Avg | Share | What it is |
|---|---|---|---|
| read | 15 ms | 1.1% | `fs::read` the whole file into `Vec<u8>` |
| **decode** | **824 ms** | **62.4%** | `Demo::parse_from_bytes(Parse)` — structural walk + full netmessage decode |
| **drop** | **441 ms** | **33.4%** | freeing the decoded frame tree |
| events | 38 ms | 2.9% | the `AnalyzerState` event loop (13 handlers/event) |
| serialize | 2 ms | 0.2% | `serde_json` of the IPC payload |
| **total** | **~1.3 s** | | |

Structural walk alone (`MessageDataParseMode::None`, no netmessage decoding)
is ~180 ms — so **~650 ms of the 824 ms decode is netmessage parsing
specifically**, not directory/frame bookkeeping.

Netmessage stream composition (summed across the 4 demos, 1.8M messages):

- **74.6% of all messages are decoded then discarded** — nothing in
  `analysis/src/lib.rs` reads them.
- Three message types are 68.5% of all volume, **100% discarded**:
  `SvcClientData` (24.0%), `SvcDeltaPacketEntities` (24.0%), `SvcSound` (20.5%).
- The analyzer's full consumed set: EngineMessages `SvcDirector`, `SvcHltv`,
  `SvcServerInfo`, `SvcStuffText`, `SvcTime`, `SvcUpdateUserInfo`; UserMessages
  matching `is_relevant_message()` in `analysis/src/lib.rs` (~line 232):
  `RoundState, ClanTimer, TimeLeft, WaveTime, TeamScore, ScoreShort, ObjScore,
  Frags, PClass, PTeam, ScoreInfo, ScoreInfoLong, SayText, TextMsg, DeathMsg,
  PStatus, Scope, CurWeapon, ReloadDone, ResetHUD, Health`.

Debug vs release: only ~1.3-1.7x, not the 10x+ you'd expect from an
unoptimized build. `dem-patch` is a workspace **dependency**, so
`[profile.dev.package."*"]` (root `Cargo.toml`) already builds it optimized
even under `tauri dev`. Not a real lever — don't spend time here.

## What this rules out

- **The analyzer's own event-loop logic is not the bottleneck** (2.9%). The
  old `parse_with_diagnostics` machinery only ever measured that loop in
  isolation, which is why tuning it seemed to change nothing; it was deleted in
  Tier 2.
- **IPC / frontend render is not the bottleneck.** Payload is ~0.3 MB;
  serialize + Tauri IPC + `JSON.parse` is single-digit ms.
- **File read is not the bottleneck** (~1%). Don't memory-map the file — it
  wouldn't help and adds complexity.

## What actually costs the ~1.3s: decode + drop (95.8% combined)

This is the real finding. `Demo::parse_from_bytes(..., MessageDataParseMode::Parse)`
fully decodes every netmessage into typed structs — including the 74.6% of
messages the analyzer never reads — and then that entire tree gets dropped a
few hundred ms later, which is itself expensive. The drop cost being almost as
large as the decode cost (441ms vs 824ms) points at allocation-heavy
representations rather than the walk itself — most likely
`Delta = HashMap<String, Vec<u8>>` (per-entity-update delta table) in
`dem-patch/src/types.rs`, given every `SvcDeltaPacketEntities` message
(24% of all messages) builds one. **Not independently profiled with a memory
tool this session — the 441ms drop-cost measurement is real, but "which
allocation is responsible" is inference from reading the types, not a
heap profile.** If you want to confirm before doing the bigger delta-rewrite
work (Tier 4), that's the first thing to instrument.

## Verified separately (source-read, not benchmarked)

- **`native/src/patch/scanner.rs::scan_demo_for_highlights`** (called by
  `studio/src-tauri/src/scan_manager.rs::scan_directory_impl`,
  i.e. every Capture Studio folder scan) already calls
  `analysis::Analysis::try_from_bytes(&bytes)` — **the exact same full parse**
  `analyze_demo_full` does — for every demo it scans, then discards
  everything except `(tickrate, streaks, is_pov, local_player_index,
  playback_frames, match_start_tick, frame_times)`. Confirmed by reading the
  function body directly. This is real, reusable work being thrown away — see
  Tier 3.
- **`Analysis` and `FileInfo` already derive `Serialize`/`Deserialize`**
  (`analysis/src/lib.rs` ~line 225, `native/src/lib.rs` ~line 29) — a JSON
  cache needs zero new derive work.
- **Incidental bug, resolved 2026-08-22 by removal:** the old `analyze_demo`
  command fed an inline telemetry panel from top-level keys the serialized
  `Analysis` never had, so it paid the full parse and always rendered nothing.
  The command, its panel and its IPC wrapper are gone; the "View Match
  Telemetry" button jumps to the Demo Analyzer instead.
- Confirmed directly in this session's own build output:
  `[profile.release]` in `studio/src-tauri/Cargo.toml` is silently
  ignored by Cargo ("profiles for the non root package will be ignored,
  specify profiles at the workspace root") — profiles only apply from the
  workspace-root `Cargo.toml`. Zero runtime effect today; harmless but
  misleading config.
- `panic = "abort"` in the workspace root `Cargo.toml`'s `[profile.release]`
  means the `std::panic::catch_unwind` in
  `Analysis::try_from_bytes_with_progress` (`analysis/src/lib.rs` ~line 615)
  cannot actually catch anything in release builds. Correctness/crash-handling
  gap, not a speed issue — flagging so it doesn't get mistaken for "handled."

## What was built (Tiers 1a, 1b, 2, 3: all done)

- **Tier 1a, on-disk analyzer cache.** One JSON file per demo under
  `%APPDATA%\dod-studio\analyzer_cache\v<SCHEMA_VERSION>\<fnv1a of the canonical path>.json`,
  valid while the demo's size and modified time match. The code is
  `analysis/src/cache.rs` (`SCHEMA_VERSION`, currently 4), used by
  `native::run_analyzer_cached`; write errors never fail the analysis. A warm
  open is about 10-15 ms; a cold one still costs the full parse. **Bump
  `SCHEMA_VERSION` whenever what gets computed changes**, or an old entry
  silently deserializes with the new field missing. Older version folders are
  swept in the background (#510).
- **Tier 1b, progress events.** `analyze_demo_full` emits `analyzer_progress`
  (`{processed, total}`), throttled to 33 ms per CLAUDE.md. A cache hit never
  calls the progress callback, so the progress bar appears on cold parses only.
- **Tier 2, dead code.** `parse_with_diagnostics`, `ParseDiagnostics` and
  `check_states_equal` are deleted.
- **Tier 3, cache warm-up from the scan.** `scan_demo_for_highlights_with_analysis`
  reads the demo through `run_analyzer_cached`, so a Capture folder scan fills the
  cache for the Analyzer (#512). The separate `native::warm_analyzer_cache`
  write after it saved the same entry again, stamped after the parse, and was
  removed with #1971: a demo finished copying meanwhile kept the analysis of
  its first part.
- **Free off the calling thread (#511).** The decoded demo is dropped on a
  background thread, taking the drop row of the baseline off the open path.

### Tier 5: what was built (#37)

Profiled first, as #37 decided. The benchmark now counts heap blocks and the
heap's peak per phase (`benchmark/src/alloc_counter.rs`) and the decoded
tree's delta tables and fields (`benchmark/src/tree_census.rs`). On 7 demos
from the PRE install's `dod\` folder (7 recorders and matches, one HLTV, 72-124
MB) plus `ci_fixture.dem`, the `HashMap<String, Vec<u8>>` deltas were 55-59% of
every heap block the decode made (a table, then a key and a value per field;
~1 M tables and ~5-7 M fields a demo), and the heap peaked at 0.86-1.4 GB.

`Delta` (`dem-patch/src/delta_fields.rs`) is now one vector of fields per
update: the name is an `Arc<str>` made once per decoder field
(`DeltaDecoderS::key`) and shared by every field decoded from it, and a value of
up to four bytes (every number type) is inline. Its API is the map's (`get`,
`insert`, `iter`, `keys`, `contains_key`, ...), and values read as `&[u8]`.
Same 8 demos, same benchmark, alternating runs on a busy machine:

| | before | after |
|---|---|---|
| decode heap blocks | 17.8-28.8 M | 6.7-11.6 M (-60%) |
| heap peak | 855-1400 MB | 539-895 MB (-35%) |
| decode | 1.16-2.47 s | 0.52-1.36 s |
| free of the decoded tree | 0.51-1.43 s | 0.21-0.73 s |

The analysis (`--dump-json`, keys sorted) is byte-identical before and after on
all 8, and the fixture's parse-and-re-encode test still gives back the original
bytes. No cached field changed, so `SCHEMA_VERSION` stays. The decode's other
6-10 M blocks are not attributed yet; the many small `BitVec` fields and the
per-message boxes are the obvious candidates.

### Tier 4: what was built (#37)

**What the scan needs from the parse.** `scan_demo_for_highlights_with_analysis`
gets a whole `Analysis` (from the analyzer cache, or a parse that fills it), and
`scan_manager::serialized_demo` stores, beside the highlights and the opening
`frame_times` (read from the raw bytes, no parse): each kill's **headshot**
(`clip_facts::streak_facts` -> `headshot_of` over `state.kill_positions`, whose
victim origins come from the entity replay over `SvcSpawnBaseline` /
`SvcPacketEntities` / `SvcDeltaPacketEntities` and, for a POV recorder, from
`SvcClientData`), and `demo_info.peak_packet_entities` (the entity count of
those same messages). The scan also **writes the analyzer cache**, which the
Demo Analyzer (Kill Map), the in-game Highlights tab
(`sys/analysis_server.rs`), demo renames, match groups and `player_index` read
back as a full analysis. And an engine message has no length prefix: stepping
over a delta message means bit-decoding it anyway. So skipping
`SvcDeltaPacketEntities` / `SvcClientData` would drop headshots and the entity
count from the scan's rows and put a reduced analysis in the cache. It is not
done; a scan that wanted it would first have to stop caching its analysis.

**What the scan skips instead: sounds.** Nothing in `analysis` reads
`svc_sound`, a fifth of all messages at about seven heap blocks each. dem-patch's
`MessageDataParseMode::ParseWithoutSounds` reads each sound through (the bit
layout is written once, `sound.rs`'s `read_sound`, so it fails where the full
parse fails) and leaves it out of the frame's list; `analysis::Sounds::Skip`
selects it and `native::run_analyzer_cached_decoding` passes it down. It is the
default: the scan, the Demo Analyzer (`analyze_demo_full` ->
`run_analyzer_cached`), the in-game analysis server, `dod-studio-cli` and the
web analyzer (`try_from_bytes_with_progress`) all skip sounds. `Sounds::Decode`
stays selectable through `try_from_bytes_decoding` / `run_analyzer_cached_decoding`
(the benchmark's default, for the before numbers). The two give the same `Analysis`, so the cache entry the scan writes is the one
the Analyzer would have made, and neither `SCHEMA_VERSION` nor
`HIGHLIGHTS_VERSION` moves. An analyzer that starts reading sounds must switch the
default back to `Decode`, and `tests_sounds.rs` fails if it doesn't. Separately,
`BitReader` now borrows the message's bytes rather than copying the rest of the
packet for every message that reads bits (both paths gain from that).

Checked on 21 PRE demos spread across the folder when the default changed, and on every demo in the PRE install's `dod\` folder (490: the `solifotw-`
set, KTP, WSOD25 and scrim POVs, 35 HLTV), with
`DOD_ANALYSIS_DEMOS=<folder> cargo test --release -p analysis -- --ignored skipping_sounds`:
the analysis is identical, or fails with the same error, on all of them. CI
runs the same check on `ci_fixture.dem` and three cut copies of it, and
dem-patch's `a_parse_without_sounds_keeps_every_other_message` checks every
other message survives in order.

Benchmark, 9 PRE demos (7 recorders, 2 HLTV, 47-124 MB) plus `ci_fixture.dem`,
two alternating rounds each; times are averages over the 10, heap ranges the
9 PRE demos':

| | before (`dev`) | Analyzer path (borrowed `BitReader`) | scan (`--without-sounds`) |
|---|---|---|---|
| decode | 681 ms | 641-650 ms | 562-589 ms |
| free of the decoded tree | 283-291 ms | 289-291 ms | 244 ms |
| end to end | 1128-1148 ms | 1097-1109 ms | 965-971 ms |
| decode heap blocks | 5.2-11.6 M | 5.0-11.3 M (-3 to -5%) | 2.7-9.4 M (-15 to -48%) |
| decode heap peak | 370-895 MB | same | 261-808 MB |

So a cold scan parse is about 15% faster and frees about 15% less; the HLTV
demos, with the most sounds, gain most (`monday-wsod25_r07_m1_h1_hltv.dem`:
decode 458 -> 290 ms, blocks 5.2 -> 2.7 M).

Re-measured when the Analyzer switched to the skip (8 PRE demos, `dod-benchmark` with and without `--without-sounds`, 4 alternating rounds on a busy desktop): decode+drop of the quietest round fell from 6.6 s to 5.5 s in total (-17%), but the other rounds varied by 5-20% either way, so read it as a gain of roughly the table's 15% with a noisy machine.

### Tier 4/5 — the plan as written before either was started (issue #37)

Tracked as [issue #37](https://github.com/ccoventry/dod-studio/issues/37). Kept in full below since it's the technical detail an implementer of that issue will actually need (which message types, which fields, why the sequencing with the stats work matters).

- **Selective netmessage parsing** (skip decoding message bodies for the
  74.6% the analyzer never reads, e.g. don't decode `SvcSound`/`SvcClientData`
  bodies past their length prefix). Real potential — could cut a large chunk
  of the 824ms decode — but genuinely risky: some of those "discarded"
  messages maintain delta/baseline state (`SvcDeltaPacketEntities` especially)
  that other decoders may depend on downstream in the same stream. Silently
  wrong output (bad scoreboard/kill numbers) is a worse outcome than "slow."
- **Rewriting the `Delta` representation in `dem-patch`** (the
  `HashMap<String, Vec<u8>>` per entity update, suspected of driving both the
  824ms decode and the 441ms drop). Bigger, cross-cutting change to a shared
  parsing crate other tools depend on.

Both need a `check_states_equal`-style correctness harness (a real "compare
before/after parsed state across a broad demo corpus" check) rebuilt and run
wide before shipping. That code was deleted in Tier 2; its pattern is still in git history
(commit `fa0d9d4`) if you want a starting point.

**This tier is not just deferred, it is actively in tension with adding more
player stats — read this before starting either.** The two biggest
"discarded" message types are also the richest untapped data source in the
whole demo:

- **`SvcClientData`** (`dem-patch/src/netmsg_doer/client_data.rs`) carries the
  POV player's per-tick `clientdata_t` delta — origin, view angles, velocity,
  health, FOV, punch angle — plus a `weapon_data_t` delta per held weapon
  (ammo/clip state). Verified by reading the decoder directly.
- **`SvcDeltaPacketEntities`** (`dem-patch/src/netmsg_doer/delta_packet_entities.rs`)
  carries an `entity_state_player_t` delta for **every player entity on the
  server** (`entity_index <= aux.max_client`), every network update — i.e.
  full positional/state data for the whole match, not just the recording
  player. Verified by reading the decoder directly.
- **Confirmed via `grep -rn "SvcDeltaPacketEntities\|SvcClientData\|entity_state\|client_data" analysis/src/*.rs`: zero hits.**
  The analyzer has never touched either stream. This is fully greenfield —
  distance traveled, movement heatmaps, average engagement distance,
  time-to-kill, ammo economy, health-over-time, positioning at death, all of
  it lives in these two message types and nothing reads them today.

Both fields decode via server-sent field definitions
(`SvcDeltaDescription` -> `aux.delta_decoders`), so the *set* of fields
available isn't fixed at compile time — it's whatever `clientdata_t` /
`entity_state_player_t` / `weapon_data_t` the mod defines. Worth dumping one
decoded delta's keys before designing anything, to see the real field list
rather than guessing from the GoldSrc SDK headers.

**Update (#448, first slice): `SvcDeltaPacketEntities` is now read.** The
analyzer replays the entity snapshots (`analysis/src/entity_replay.rs`) to
record where both players stood at every kill (`AnalyzerState::kill_positions`,
shown on the Demo Analyzer's Kill Map tab). What that settled:

- **The field dump** (`analysis/examples/position_field_probe.rs`, run on
  `solifotw-greetz1.dem` and `ktps8w3-dyelife_ih_anzio_h2.dem` (POV) and
  `ktps9qf-dice_clinic_m1_armory_h1_hltv.dem` (HLTV)).
  `entity_state_player_t` carries, most-changed first: `animtime`, `frame`,
  `angles[0..2]`, `origin[0..2]`, `blending[0..1]`, `gaitsequence`,
  `sequence`, `mins`/`maxs`, `weaponmodel`, `usehull`, `effects`, `health`,
  `playerclass`, `team`, `body`, `movetype`, `framerate`, `solid`.
  `clientdata_t` (POV only) adds `velocity[0..2]`, `health`, `fov`,
  `punchangle[2]`, `view_ofs[2]`, `flDuckTime`, `bInDuck`, `maxspeed`,
  `weapons`, `m_iId`, `ammo_shells`, `iuser1..3`, `deadflag`, `fuser2/4`;
  `weapon_data_t` has `m_iClip`, `m_iId`, `m_fInReload` and the three attack
  timers. An HLTV demo's `clientdata_t` is the proxy's own and carries no
  weapon data.
- **Positions are exact per packet, no interpolation needed.** Both demo types
  run ~95-100 snapshots a second. On HLTV every player is in every snapshot;
  on POV, teammates always are and enemies only while the recorder could see
  them -- about a third of kills on the two POV demos had one side missing,
  and those keep `None` rather than a stale position.
- **The replay had to be sequence-aware, but only just.** A naive "apply every
  delta over the latest state" agreed with it on all but 3 of 877 victim
  positions checked (`kill_position_probe`, the three demos above plus
  `ktps8w10qf-dyelife_soul_m1_saints_h1.dem`); the difference is the
  re-enter-from-baseline and reverted-field cases the unit tests pin down.
  No packets were flushed or missing a reference on those demos (9 flushed on
  the greetz one).
- **The recording player's own entity never carries an origin** -- the
  server leaves it out because the client predicts its own movement -- so on
  a POV demo that player's position comes from `svc_clientdata`
  (`ClientDataReplay`), which is encoded against the same acknowledged frame.
- **Cost: roughly +0.15-0.4 s per cold load, ~10-15%.** The replay on its own
  measured 110-160 ms on a quiet machine and up to ~260 ms on a busy one
  (`kill_position_probe`'s "replay alone", best of 3, 70-90 MB demos); the
  full analysis with and without the hook, best of 3 each on a busy machine,
  differed by ~290 ms (POV anzio) and ~300-390 ms (HLTV armory). Only ~20-45
  ms of that is reaching into `entity_states`; the rest is walking each
  delta's `HashMap<String, Vec<u8>>` -- one heap table per delta and one heap
  string per key -- so Tier 4's `Delta` rewrite is what would remove it.
  Looking the three origin keys up by hash instead measured slower. A cached
  load is unaffected. `analysis::cache::SCHEMA_VERSION` went to 6 so older
  cache entries re-parse instead of showing an empty Kill Map; the new field
  is also `#[serde(default)]`.

**Sequencing, restated plainly**: do the future-stats review first, then design the selective-parse mode around its answer (keep decoding whatever fields the stats work wants, skip only what's still unwanted regardless — e.g. `SvcSound`, `ClientAreas`, `SvcTempEntity`). Shipping Tier 4 first risks partially reverting it once a wanted stat turns out to need `SvcClientData`/`SvcDeltaPacketEntities`. The part of that review about which fields to keep is still open.

## How to verify any of this yourself

```
cargo build --release -p dod-benchmark
./target/release/dod-benchmark.exe ./local/demos
```

Reproduces the phase table and the consumed/discarded netmessage histogram
above — still accurate for a cold/cache-miss parse, since the benchmark
exercises the parse path directly and doesn't go through the Tier 1a cache.

**The cache:** open a demo in the Demo Analyzer tab, check
`%APPDATA%\dod-studio\analyzer_cache\v4\` (the current `SCHEMA_VERSION`)
gets a `<16-hex-digit>.json` file, then re-open the same demo and confirm it is
near-instant with no progress bar. A Capture folder scan fills it too, before
you ever open the Analyzer tab.
