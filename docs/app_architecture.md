# System Architecture Decisions

## Tech Stack Core
- **Language/Runtime:** Rust targeting native desktop, plus `web-analyzer`, which compiles `analysis`, `dod` and `dem-patch` (not `native`) to `wasm32-unknown-unknown` for the browser analyzer.
- **UI Framework:** Tauri v2 backend + Vite/JS frontend (`studio/`), current since the `feature/tauri-migration` merge to `dev` (2026-08-18).

## Workspace Module Boundaries
- `native/`: Core engine — binary stream patching (`patch/`), FFmpeg transcoding (`hlcr/`), and `native/src/shared/` (shared types/path-resolution helpers — nested inside `native/`, not a top-level workspace crate). Also in it:
  - `capture_engine.rs`: runs a capture batch, launching HLAE and `hl.exe` and watching their markers.
  - `obs/`: OBS capture mode (obs-websocket client, profile/scene provisioning, marker tailing from the log and the game's events pipe).
  - `hd/`: the app's side of HD textures — what is built, fetching the upscaler, a private Python, running the build scripts.
  - `sys/`: OS helpers, including the game pipes: `game_remote.rs` sends console commands to a game Studio launched, and `analysis_server.rs` analyses demos for the in-game window. Both talk to the hook DLL.
- `goldsrc-hooks/`: the 32-bit DLL injected into `hl.exe` beside HLAE's (see `docs/features.md` section 5).
- `studio/src-tauri/`: Tauri backend — Rust command handlers bridging the frontend to `native`/`analysis`/`hl-demo-auditor`, one manager per area (`capture_manager`, `scan_manager`, `game_process_manager`, `launch_error_boxes` (the error boxes of a Launch Game or preview launch), `demo_preview`, `obs_manager`, `render_manager`, `map_manager`, `hd_manager`, `settings_manager`, `updater_manager`, `audit_manager`, `dir_browser`).
- `studio/src/`: Vite/JS frontend modules (one file per pane, e.g. `capture_pane.js`/`render_pane.js`). No native threading or direct `std::fs` — everything crosses the Tauri IPC boundary.

## State, Memory, & Concurrency Rules
- **State Ingestion:** Telemetry/progress crosses the Tauri IPC boundary as events; see CLAUDE.md's "Telemetry Throttling" rule (~30fps/33ms throttling via an `Arc<AtomicU32>` debouncer).
- **Micro-Stutter Protection:** Highly accessed internal asset catalogs are wrapped in `std::sync::RwLock`. Under no circumstances should blocking mutex synchronization primitives be introduced directly on the UI frame loop thread.
- **Network Header Alignment:** Network messages expect exactly 468 bytes of header data before reading payload lengths. Ensure byte streams slice exactly on this structural boundary before passing to structural deserializers.
- **Memory Safety Guardrails:** Never use fixed-size stack buffers (`[u8; N]`) for binary stream slicing inside the engine memory layer. Always use heap-allocated `Vec<u8>` gated by explicit 2MB payload limits to avoid stack overruns during memory injection.
- **Pure Float Timestamps:** Purge all average `demo_fps` math estimations when synchronizing highlights. Timeline alignment must rely strictly on extracting absolute binary float timestamps (`Arc<Vec<f32>>`) during the initial engine scan and mapping them via binary search to prevent drift over long matches.
  - **The rule binds verification too, not just the pipeline.** Checking a timestamp-walked value by converting ticks to seconds with a demo-wide average reintroduces exactly the drift the walk exists to avoid, and the error is signed both ways — so it reads as the *code* being inconsistent. Auditing a verified capture this way produced up to 6% scatter on the longest clips while the short ones matched to two decimals, which looks like a real defect and is not one. When a check disagrees with a walked value by a length-proportional amount in mixed directions, suspect the check. Cross-check against something with its own clock instead (see `sound.wav` in `docs/hlae_protocols.md`).
- **A Check Must Model What the Engine Does, Not What the Data Says.** The decal flush's camera test asked whether a *coordinate* was in shot; the engine draws the decal on the *surface nearest* that coordinate, which can be a face pointing the other way. Selection and statistic were internally consistent, agreed with each other, and were wrong together — the statistic reported zero on-camera positions while 437 of them were drawing onto walls in plain view. Worse, the mismatch inverted the filter: a coordinate buried in a wall is occluded from everywhere by construction, so it scored as the *safest* candidate available. When a check and the thing it protects disagree, look first for a step the engine performs that the check does not model. See `decal_draw_point` and `docs/goldsrc_dod_quirks.md`.
- **Eager Layout Gating:** Always toggle active state flags (e.g., `capture_engine_running = true`) to true *prior* to launching asynchronous background threads, so a double-click/double-launch can't race the flag being set. The frontend achieves the same guard by disabling the triggering button/input in the DOM once the flag flips.
- **Array Bounds Clamping Danger:** When executing time-offset walkbacks (e.g., `find_tick_backwards`), out-of-bounds guards must explicitly return the requested `start_frame` unmodified. Using `.min()` on an array truncates valid late-game frame indices to local minimums.
- **Serialization Fallback State:** Struct fields wrapped in `Arc<Vec<f32>>` marked with `#[serde(skip)]` will deserialize into empty arrays, not `None`. Fallback validation logic must strictly check `array.is_empty()`.
- **Multi-Demo Array Routing:** When passing global state (like `frame_times` arrays) into a batch processor, strictly use a `HashMap<String, Arc<Vec<T>>>` keyed by demo filename to prevent out-of-bounds slice mapping on secondary files.

## Frontend & UI Integrity
- **Tauri IPC Silent Failures:** Asynchronous Tauri `invoke` commands silently swallow Rust backend errors if `.catch()` is not implemented. Always enforce `.catch((err) => ...)` at all IPC boundaries.
- **Dialog API Enforcement:** Manual text inputs for OS file paths introduce severe string escaping vulnerabilities. Exclusively mandate native folder pickers (e.g., `@tauri-apps/plugin-dialog`) for filesystem routing.
- **UI vs. Data Initialization Desync:** Applying data filters exclusively at the UI rendering layer causes active state blocks to process visually hidden data. Enforce data filtering constraints directly on struct defaults during backend ingestion.
- **State Management:** Prioritize read-only status labels over duplicate inputs for shared values to maintain a single source of truth and prevent configuration drift.
- **State Sync:** Following data ingestion events (e.g., a project load), clear stale application state explicitly. The frontend then just re-renders on state change directly (e.g. `renderMasterList()`).
- **Timeline Hydration:** User-selected JSON index parameters (e.g., `start_kill: 0`) must not be parsed as physical ticks. Map them to float times and execute a linear search against the global `frame_times` array. Calculate `DEMO_END` using `total_demo_frames`, not localized streak lengths.
- **Tauri Plugin Architecture:** A Vite frontend capability (e.g., `fs:default`) will silently fail if the corresponding backend Rust crate (e.g., `tauri-plugin-fs`) is missing from `Cargo.toml` or not initialized in the builder chain.
- **IPC Hardware Queries:** Cross the IPC boundary to execute OS-level `sysinfo` queries to gauge capacity. Do not rely on local frontend arrays (`targetDrives.length`) for hardware estimations.

## Filesystem & IO Routing
- **NTFS `read_dir` Non-Determinism:** `std::fs::read_dir` order is non-deterministic on Windows. Sort shared state collections built from a directory walk precisely at the background ingestion layer using `binary_search_by` and `insert`. Do not use `.push()` followed by `.sort_by()` to avoid O(N log N) overhead choking the thread.
- **Filesystem Semantics:** Enforce `remove_dir_all` strictly for HLAE/Engine signal folders (`DOD_STUDIO_EXIT_TRIGGER`). Reserve `remove_file` for persistent configuration artifacts.
- **Waterfall Resolution Pattern:** External tools (e.g., FFmpeg) must utilize a prioritized resolution chain: User Override -> Bundled Local -> System Path.
- **Data Portability:** Path resolution (Saved Path -> Project Root -> Last Used Directory -> Game Directory) must be dynamically computed in memory. Never destructively overwrite relative saved JSON paths with locally resolved absolute paths.
- **Watermarking Pattern:** Output generated assets tracking using 1:1 sidecar files (`.dodstudio_preview`) to maintain atomic cleanup and file-system renaming resilience, avoiding master list locks.
- **The Game Folder Comes From `native::shared::paths`.** Never join `"dod"`, `"dod_addon"` or `"dod_downloads"` onto an install: use `mod_dir`, `addon_dir`, `downloads_dir` (or `mod_dir_for_exe`), which name the Game Folder setting (#402). It is process-wide (`set_game_folder`), set by Studio when settings load and on every save, because most callers hold only an `hl.exe` path; the CLIs and tests get the default, `dod`. The hook DLL reads the same name back off the game's `-game` (`goldsrc-hooks/src/game_folder.rs`), and the HD and Blender scripts get it as `HD_GAME_FOLDER` / `--game-folder`.
- **`game_path` Names `hl.exe`, Not the Folder.** Every consumer reads `Path::new(&config.game_path).parent()` and joins from there, so a value pointing at the directory silently resolves one level too high — `dod_dir` becomes the game folder's *parent* plus `dod`. Nothing errors; the code just reads and writes somewhere else. This was live in the builder's own test helper, where it put every test's helper and chain `.cfg` files into a single shared `%TEMP%/dod`.
- **A Test Run Must Not Write Outside the Repo and Its Scratch.** `log_markdown` once resolved
  its destination straight from `get_appdata_dir()`, so `cargo test` appended fixture sessions into
  the user's live activity log: entries naming demos like `no_such_demo_should_ever_be_read.dem`,
  under their own session headers, indistinguishable from a genuine capture that failed. That
  matters here because the activity log is this project's primary record of what a capture did, and
  the whole decal-flush investigation was reconstructed from it. `activity_log_dir()` redirects
  through `DOD_STUDIO_LOG_DIR`, then falls back to a temp scratch (`dod_studio_test_logs`) under
  `cfg(test)` and in any build with the `native` cargo feature `test-log-redirect` (#1883, which
  replaced #1867's check of the exe's `<name>-<16 hex digits>` file name). The feature is switched
  on only by `[dev-dependencies]`: `native`'s own (a self dev-dependency) and `studio/src-tauri`'s.
  So integration tests, doctests, examples, `--release` test runs and `studio`'s tests are all
  covered, and a normal build, `cargo run`, `npm run tauri dev` and `tauri build` never get it
  (`source-checks/tests/test_log_feature.rs` checks that with `cargo tree`). Not covered: a new
  crate that links `native` without that dev-dependency, which needs the env var. One side effect:
  an exe a test or `--all-targets` build leaves in `target\debug` (`preview_cli.exe`,
  `check_maps.exe`, even `desktop-studio.exe`) carries the feature and logs to the temp folder
  until a plain build replaces it; the first line of its log says where it went. Verify by running
  the suite and checking that the real log's size and mtime are unchanged.
- **A Test That Writes Into a Game Folder Needs Its Own.** `build_batch_queue` writes `dodstudio_helper.cfg` and `dodstudio_chain_*.cfg` into the game folder, and deletes the previous run's on the way in. Tests sharing one folder therefore delete each other's files mid-write — a sharing violation on Windows, surfacing as an `Err` from a call every test unwraps, on a random subset of tests, only under parallelism. Name the folder from `std::thread::current().name()`: unique per test, stable across runs, so temp usage stays bounded instead of growing by one folder per run.

## Architectural Non-Goals
- No direct architectural support for alternative Source/GoldSrc modifications outside of Day of Defeat 1.3.

## Recent Architectural Changes
- **Dynamic Per-Block Drive Routing:** The AOT simulation (`build_batch_queue`) now evaluates capacity and allocates target drives on a per-block basis rather than per-demo.
- **Two-Tier Block Cutting (2026-08-18):** `build_batch_queue` used to ask one question — "do the pre/post-roll windows collide?" — and answer it by merging the two highlights into a single take, which produced one clip full of dead air whenever only the *speed-change* bookkeeping overlapped. Now split in two, both via `patch::builder::blocks_merge` with different padding: highlights merge into one take only when their **recordings** overlap (start-lead/stop-trail) or sit closer than `MIN_TAKE_SEPARATION_SECONDS` (0.5 s: HLAE takes about 0.28 s to finalise a take, and a restart sooner than that starts late and loses frames, #9); otherwise they stay separate takes, and if the fast-forward round trip between them doesn't fit, it's simply dropped — playback stays at normal speed across the gap (`chained_to_previous`, which also suppresses the `stopsound` flush, since that only exists to repair fast-forward audio drift). Both tiers key off `first_kill_frame`/`last_kill_frame` so the decision uses the same frames the record marks do, and a Kill Range edit moves both together.
- **First-Fit-Decreasing Bin-Packing (2026-08-18):** The `Chronological` allocation strategy (Next Fit, no drive backtracking — could fail a batch outright even with enough total free space across drives) was removed entirely; `DriveAllocationStrategy` no longer exists. `build_batch_queue` now always allocates each demo's clip blocks largest-byte-estimate-first (First-Fit-Decreasing) across the configured capture drives, so a big clip doesn't get stranded because an earlier, smaller clip already claimed the only drive with room for it.
- **Junction-Based Pathing:** Bypassed GoldSrc string limit and escape constraints by generating temporary OS-level directory junctions (`_route_N`) in the game directory. **Both junction families are owned by `WorkspaceGuard`** (2026-08-26): `dod_pool_N` created in `capture_engine`, and `_route_N` created in `build_batch_queue`. The latter leaked for a long time because the function that creates them returns long before a batch ends, so it has no position from which to clean up — the only thing that ever removed one was the *next* batch reusing that index. Anything created beside `hl.exe` has to be registered with the guard that outlives the capture, not cleaned where it was made. `remove_dir` unlinks a junction without touching its target, and `NotFound` is expected for indices a batch never routed to.
- **Alias Injection:** The VDM generation now maps `mirv_movie_filename` commands to the generated junctions via aliases in `dodstudio_helper.cfg`.
- **GC Architecture:** Garbage collection policies (configuration) are decoupled from mechanisms (execution), ensuring the `Drop` trait remains lightweight.
