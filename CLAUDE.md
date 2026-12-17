# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working in this repository.

## Project Overview

`dod-studio` is a high-performance pipeline for capturing, patching, and analyzing **Day of Defeat 1.3** (GoldSrc engine) demo files (`.dem`). It drives **HLAE** (Half-Life Advanced Effects) and `hl.exe` headlessly to batch-record highlight clips out of recorded matches, transcodes the results via FFmpeg, and parses demos for match analytics (scoreboards, kills, chat, rounds). The active desktop application is a Tauri + Vite frontend (`studio/`).

---

## Workspace Layout & Module Boundaries

Cargo workspace (`Cargo.toml`, resolver "3", edition 2024) containing the following members:

- **`dod/`** — Low-level `nom`-based binary parsers/types for DoD 1.3 demo message structures. Pure parsing primitives (no I/O); consumed by `analysis` and `native`.
- **`analysis/`** — Turns parsed demo data into match analytics (`scoreboard.rs`, `kill.rs`, `chat.rs`, `round.rs`, `mortality.rs`, `player.rs`, `clan_match.rs`, `localization.rs`). Entry point: `Analysis::try_from_bytes_with_progress`.
- **`dem-patch/`** — Vendored fork of the `dem` crate (`[patch.crates-io]`). Low-level demo bit/byte reading/writing (`bit.rs`, `byte_writer.rs`, `demo_parser.rs`, `demo_writer.rs`, `delta.rs`).
- **`native/`** — Core engine crate containing almost all non-UI logic:
  - `capture_engine/` (a folder: `mod.rs`, `launch.rs`, `markers.rs`, ...) — Orchestrates capture batches: spawns HLAE/`hl.exe`, drives playback, injects console commands at scheduled ticks.
  - `patch/` — Demo-file binary patcher (`engine.rs`, `builder/`, `scanner.rs`, `highlevel.rs`, `types.rs`). Scans, injects (bookmarks, director commands, `DRC_CMD_INEYE`), and rewrites GoldSrc frames.
  - `game_config/` — The game's own `.cfg` scan and report (read-only), command tiers, and the capture init commands (`cfg_scan.rs`, `cfg_report.rs`, `init_commands.rs`).
  - `maps/` — BSP reading, a demo's map reference, map checks and missing-map downloads (`bsp.rs`, `map_check.rs`, `map_fetch.rs`).
  - `decals/` — The decal flush (`decal_strip/`) and the decal probes.
  - `hlcr/` — Take management & FFmpeg transcoding (`renderer.rs`, `scanner.rs`, `config.rs`, `autosave.rs`).
  - `shared/`, `sys/`, `utils/` — Path resolution, disk-space queries, demo hashing.
  - `src/bin/preview_cli/main.rs` → `preview_cli` binary: Headless entry point with drag-and-drop support. (`src/bin/cli.rs` is a different binary, `dod-studio-cli`.) `autobins = false`: every binary is listed in `native/Cargo.toml`, and one-off R&D probes live in `native/examples/`.
- **`hl-demo-auditor/`** — Standalone duplicate-demo detector using size + header hash (`fnv1a_hash`).
- **`benchmark/`** — Performance benchmarking binary for the parsing/patching pipeline.
- **`studio/`** — Active Tauri v2 + Vite/JS frontend workspace (`src-tauri/` backend and `src/*.js` frontend modules).
- **`goldsrc-hooks/`** — 32-bit companion DLL injected into `hl.exe` alongside HLAE's: HLTV sound/viewmodel fixes, HUD/scoreboard/crosshair/kill-feed control, the decal clear, HD textures, and the `ds_*` console surface (`docs/dodstudio_commands.md`). Builds only for `i686-pc-windows-msvc`: `cargo build -p goldsrc-hooks --release --target i686-pc-windows-msvc --lib`. See `goldsrc-hooks/README.md`.
- **`lock-recover/`** — Std-only `lock_or_recover` / `read_or_recover` / `write_or_recover` helpers that carry on past a poisoned `Mutex`/`RwLock` (debug and test builds only; #1377). Builds for the host, i686 and wasm32; used by `native`, `analysis`, `goldsrc-hooks`, `hl-demo-auditor` and `studio/src-tauri`.
- **`web-analyzer/`** — `analysis` compiled to `wasm32-unknown-unknown`, deployed to GitHub Pages on every push to `main` (`.github/workflows/deploy_web.yml`). The page lives in `www/` and draws its report with Studio's own modules (`studio/src/analyzer_report.js`, `base.css`, `analyzer_report.css`), bundled by Vite (`npm run build:web` in `studio/`, #238): those files, and whatever they import, stay free of Tauri.

> The GoldSrc HLDEMO → Xash3D IDEM transcoder for the browser preview viewer moved out of this repo entirely: it now lives at `ccoventry/dod-web-demo-viewer` (`xash-transcode/` + a hand-synced copy of `dem-patch/`), since that's the repo the browser preview viewer itself lives in. dod-tools' old `experimental/xash-transcode` branch is kept only as a historical record — do not add new commits to it, and do not open PRs against it. See `docs/web_preview_viewer.md` in the new repo before touching that code.

---

## Common Development Commands

    # Build workspace binaries
    cargo build --workspace
    cargo build --release --workspace

    # Execute test suites
    cargo test --workspace
    cargo test -p analysis            # Single crate
    cargo test -p native patch::      # Single module

    # Run headless preview CLI
    cargo run -p native --bin preview_cli -- <path-to-demo-or-folder>

    # Desktop App Dev Loop (Run from studio/)
    cd studio
    npm install
    npm run tauri dev     # Launch Tauri window with Vite HMR
    npm run dev           # Vite dev server only
    npm run build         # Production Vite build

### Formatting

The tree is rustfmt-formatted and CI's Clippy job gates on `cargo fmt --all --check` (#235). Format with the CI-pinned toolchain, not your default one, since rustfmt output can shift between releases:

    rustup run 1.98.1 cargo fmt --all

The one-time whole-tree reformat is listed in `.git-blame-ignore-revs`; run `git config blame.ignoreRevsFile .git-blame-ignore-revs` once per clone so `git blame` skips it.

Clippy is pinned the same way; your default toolchain misses lints CI catches:

    rustup run 1.98.1 cargo clippy --workspace --all-targets -- -D warnings

### Build traps

- **Build the hook DLL first in a fresh checkout or worktree.** `studio`'s build script checks that `target\i686-pc-windows-msvc\release\dodstudio_goldsrc_hooks.dll` exists (a Tauri bundle resource); without it the whole workspace fails to build, far from any code. The path is the checkout's own `target\` (`tauri.conf.json`'s resource), whatever `CARGO_TARGET_DIR` says, so a worktree with its own `CARGO_TARGET_DIR` copies the built DLL into its own `target\i686-pc-windows-msvc\release\` too. Give each worktree its own `CARGO_TARGET_DIR`: a shared one silently reuses another worktree's artifacts.
- **`npm run tauri dev` watches the workspace.** Any file write in that checkout restarts Studio, and every process Studio started inside cargo's kill-on-close job object dies with it (OBS, FFmpeg). Steam (#544) and the game (HLAE and `hl.exe`, started through WMI by `native::sys::launcher`, #545) are started outside the job and survive, but the restarted Studio only catches up on a running batch once it ends. While the app is running from a checkout, edit in a separate worktree.
- **JS unit tests:** `npm run test:unit` (Vitest, `studio/src/*.test.js`) runs in CI alongside the Playwright e2e suite.

---

## System Guardrails & Agent Directives

### Context & Execution Boundaries
- **Context Scope:** Don't scan `target/` or `Cargo.lock`. `local/` (gitignored) holds large demos, screenshots and review files: read only the files you're pointed at.
- **What goes in `local/`:** test DLL folders (`local\test-<issue>\`), stills for a review (`local\review-images\<issue>\`), the demos older tests and dev tools still read by name (`local\demos\`; new tests follow "Tests that need a real demo" below), the unattended pass's brief, game lock and results (`local\unattended\`), and long-lived reference data. Everything else (R&D output, probe dumps, backups of install files taken before a test, demos a test derives) goes in the test folder your `CLAUDE.local.md` names, under the issue; a backup is deleted when its PR merges or closes. Never copy a demo from a library into the repo: read it where it is (`DOD_ANALYSIS_DEMOS` and friends, below). `local/` is not a scratchpad: it reached 12 GB of copies and leftovers before the 2026-12 clean-up.
- **Locked Files:** Do not modify build/deployment configs, environment files, lint rules, or public APIs unless explicitly requested.
- **Code Edits:** Apply minimal changes directly to files. Never rewrite unchanged lines or entire files unnecessarily.
- **Ambiguity:** State critical technical assumptions once and proceed. Fail loudly on blocking errors.
- **Organise as you build, not in a later cleanup:** every file, in every crate and language, holds one area of the app. Code that belongs to another area goes in that area's file, or a new module, when it is written, never in whichever file is open or nearest. No file is a dumping ground for everything loosely related to it: a big file with one job is fine, a small one doing three jobs is not, and line counts only prompt the question (#1107). The full set, one task per function included, is [`docs/coding_standards.md`](docs/coding_standards.md): read it before writing code, and check a PR against it before opening it.
- **`studio/src/main.js` only wires:** it holds the app state, the factories' wiring and the boot order. A new feature goes in its own module with a `createX({ getDemos, ... })` factory (`project_session.js`, `queue_scan.js` are the pattern) from its first line, and is wired in with one `startX`/`createX` call (`open_from_explorer.js`, `folder_pools.js`). `main_js_budget.test.js` flags drift (#683); it is a guideline, not the target. When one wiring line is all that pushes main.js over, raise `BUDGET` and say why in the PR. Never shorten comments to fit, and never keep logic in main.js because it still fits: move it out (#1106).

### Comments & Docs
- **App text is a named constant or function, not an inline literal:** errors, prompts, usage and status lines go in the area's catalog (`studio/src/strings.js` assembles one file per area in `studio/src/strings/`, and new text goes in its area's file (#604); `studio/src-tauri/src/messages.rs`, `native/src/messages.rs`), and the real binaries' output (`preview_cli`, `dod-studio-cli`, `check_maps`, `check_cfgs`) goes through `native/src/messages.rs` too. Key lookup is only for the game's own `#` strings and `weapon.*`, which are game vocabulary. Dev-only binaries and `native/examples/` keep their `println!`s. A new bin that a player or the app runs is added to that list (#237).
- **Comments say why, in the present tense.** No session narrative ("the user asked…", "per user", "tonight") and no decision dates: cite the issue or PR (`#214`) and let git history hold the story. Keep a date only when it dates a measurement. (#649 removed ~40 such comments.)
- **Players, recorders and users are written about without a gender** in docs, app text, issues and PRs, and in new or edited comments (older comments are reworded when their line is touched): "the player", "they", "their recording", never he/his/him. Women play DoD too (#2062). Quoted game text and names in a source citation stay as written. `source-checks/tests/gendered_text.rs` fails CI on he/his/him/himself in the app's text catalogs; docs are left to review.
- **Renaming a feature, tab, setting or command:** grep comments, `docs/`, READMEs, `goldsrc-hooks/ui/Commands.txt` and `goldsrc-hooks/tools/` for the old name in the same PR; a renamed `ds_` name also gets a row in `goldsrc-hooks/src/old_names.rs`, which makes the old name a deprecated command that runs the new one (#1877; one whose meaning changed also goes in its `MEANING_CHANGED` list and only prints the new name), so neither may be the whole start of a registered name (#1857). Most wrong comments found by the 2026-10 audits were left behind by a rename (#653: "Killstreaks" → Highlights).
- **A comment or doc never relies on a file in `local/`:** nobody else has it, so the reasoning or measurement it cites goes in `docs/` (or the comment itself) in the same PR. A `local\review-images\` still may be cited as extra evidence, named as kept out of the repo.
- **A new file in `docs/` gets a line in `docs/README.md`.** A plan that's done moves to `docs/archive/` (#638, #642).
- **Housekeeping follows [`docs/housekeeping.md`](docs/housekeeping.md)** (#1422): a light pass at the end of a session, a full one weekly, and a report the owner approves before anything is closed, merged or deleted. When the main session (the one the owner is talking to, not a subagent, review or unattended pass) starts, it reads the pass log at the end of `docs/housekeeping.md`; if the last `full` row is more than 7 days old, its first reply says so in one line and offers the full pass, unless the owner already declined it today. A decline is not logged in the repo: it is kept on the owner's machine for that day only (housekeeping, "When"). Step-back reviews ([`docs/step_back_reviews.md`](docs/step_back_reviews.md)) run on demand; when the newest date in that file's log is more than 7 days old, the main session may suggest one in a line, once, never blocking.
- **SteamIDs and player names are fine in tests, fixtures and docs:** they are public, shown on every server a player joins, and every real demo carries them. Keep local filesystem paths out (`C:\Users\<name>\…`); use a made-up path.
- **The repo is public: private details never go into a commit, PR or issue text, or a comment:** real local paths (use a made-up one like `C:\Users\<name>\…`), personal email addresses (commits use the GitHub noreply address), and other machines' names or private drive layouts. Each person keeps their own private list of what to avoid in their `CLAUDE.local.md`. `source-checks/tests/private_paths.rs` fails CI on a real Windows user folder in any tracked text file.

### Terminal & Shell Rules
- **Diagnostics:** Never output raw compiler logs. Provide concise, single-sentence failure summaries and direct mechanical fixes.
- **Long output goes to a file, not into context:** send build and test output (`cargo`, `npm`, `game_probe.py`, CI logs) to a log file in the test folder and read back only its end or its failures (`tail -40`, a search for `error`/`FAILED`/`panicked`). Every later step of an agent re-reads what is already in its context, so one 20k-character log is paid for hundreds of times; the 2026-12 usage review counted 524 such results in four days. When Claude Code's `bashOutputMaxChars` cuts a command's output short and saves the rest to a file, read that file by searching it, not whole.

### GitHub Issues & PRs
The full rules, with their reasons and examples, are in [`docs/pr_rules.md`](docs/pr_rules.md): read it before opening a PR or an issue, before writing a findings comment, and before merging. The ones that matter most:
- **Every PR targets `dev`** (`gh pr create -B dev`); the only PR into `main` is a `dev` → `main` release, and `main` is synced back into `dev` with a merge commit, never squash.
- **Every PR body starts with a `Release note:` line** for players (`none` for internal work); a PR that changes what an unreleased PR added also carries `Supersedes release note: #NN`.
- **Names:** branch `<type>/<short-slug>-<issue>` (`feat`, `fix`, `chore`, `docs`, `ci`, `test`, `rnd`); PR title one plain line saying what changes for a user, ending `(#NN)` or `(part of #NN)`, no `feat:` prefixes, R&D PRs start `R&D: `; issue title in plain words, its kind set as GitHub's issue type (Bug, Feature, Task; research keeps an `[R&D]` prefix), priority in the Priority field, area as an `area:` label.
- **Link a PR to the issue it finishes** with the GraphQL call in `docs/pr_rules.md` as well as `Closes #NN`; partial work writes "Part of #NN". Issues close when the PR merges into `dev`.
- **Before starting an issue,** search open PRs for it (`gh pr list -S "#NN"`).
- **Merging into `dev`:** one PR at a time, branch up to date, CI green: `python -I tools/agent-kit/merge_train.py`. A PR stacked on another branch gets no CI: say so and post local results.
- **Questions for the owner go on #1936's first post** (edited, never commented on), never in a new issue; commit subjects write `part of #1936`, never `(#1936)`.
- **No issue after every PR by habit:** file one only for work deliberately not done now.
- **A PR merges only when every review finding has an outcome and every test step has run.** Outcomes: `Fixed in <commit>: <what>, test <name>`, `Filed #<n>` (only for a problem the PR did not cause), `No effect: <reason>`; `Waiting: <what, where>` while a step or owner question is open. Severity never decides it: a low or a nit gets an outcome too. They go in a comment whose first line is exactly `## Review findings`, then either `none` alone or one table in the exact format `docs/pr_rules.md` gives, which `merge_train.py` checks; only the owner may waive that check. Agent test steps are run by the PR's author before the comment (game steps on the Brain account, with the game lock and `DOD_STUDIO_LOG_DIR` set to the test's folder); a step that can't run yet waits on #1909's in-front list with the PR unmerged. An agent's "dropped", "already fixed" or "duplicate" list is checked item by item against the code. Read `docs/pr_rules.md` before writing a findings comment or running a test step.
- **One full review per PR, then only what changed:** a fix round that does only what the review proposed gets no review, but one that grows past it does, and either way the fixes get their tests, green CI and findings rows; a changes-only review runs on Sonnet; after a third fix round with findings still open, ask the owner instead of starting a fourth. Review prompts start from `tools/agent-kit/REVIEW_BRIEF.template.md`.
- **When the owner corrects a mistake,** the lesson goes to its home in the same session (CLAUDE.md, a `docs/` file or `docs/housekeeping.md` section 12), and the reply names where it went.

### Changing CI (`.github/workflows/`, rulesets)
Read [`docs/ci_rules.md`](docs/ci_rules.md) before changing a workflow or ruleset. In short: a new check is its own parallel job, every cargo command takes `--locked`, the Rust cache is saved only from dev, no `paths-ignore` on a workflow with required checks, areas are skipped per job through `.github/scripts/ci_changes.py`, and a new required check joins both rulesets only after its workflow is on dev.

---

## Concurrency, Rust & Memory Constraints

- **WASM Protection:** `web-analyzer` compiles `analysis` (and the `dod`/`dem-patch` parsers under it) to `wasm32-unknown-unknown`, so in those crates keep threads, `std::fs` and `std::process` behind `#[cfg(not(target_arch = "wasm32"))]`. `native` has no wasm32 gates: nothing compiles it for wasm32, and its old egui-build gates were deleted (#634), so don't add any there. A web feature that needs `native` code moves that pure code into a small wasm-safe crate instead. Before deleting anything that looks unused, read the `#[cfg]` lines around it.
- **Hot-Path Locking:** No blocking mutexes in code that runs every game frame (`goldsrc-hooks`: `HUD_Frame`, `HUD_AddEntity`, render detours) or in Tauri event handlers. In `goldsrc-hooks` the rule is about locks another thread takes: one only the engine thread takes never waits; a lock shared with a worker is read with `try_lock`/`try_read` from the frame path (`goldsrc-hooks/README.md`, "Threads and locks", #1808). Use `std::sync::RwLock` for shared lists and atomics/channels for cross-thread signaling.
- **One thread patches the game:** `goldsrc-hooks`' per-frame work (`commands::poll` and everything it calls) runs on the engine's thread from `HUD_Frame`; the fallback timer thread only runs it when that hook never installed. Two threads must never write code at once: `patch::write_code_bytes` flips the page protection around each write, and two writers on one page turned a write into an access violation on the first frame (the 2026-10-12 crash, both cvars flipped by settings.cfg on that frame). Every write that changes page protection, code or pointer slot, goes through `patch.rs` (`write_code_bytes`, `write_pointer`): one lock for all our threads, and a fault handler that re-arms a page another writer (HLAE) made read-only mid-write. Never call `VirtualProtect` around a write yourself (#1059: the start-up watch's import hooks and the worker's crashed the game that way).
- **Telemetry Throttling:** Background progress channels must throttle update traffic to ~30fps (~33ms) using an `Arc<AtomicU32>` debouncer to prevent event loop flooding.
- **Process Lifecycles:** Never block on an external process (HLAE, `hl.exe`, FFmpeg). Poll it (`child.try_wait()`, or the process list for `hl.exe`, which HLAE starts and Studio does not own) with a sleep matched to what you are waiting for: ~16 ms when acting on timing-critical signals (OBS mode's console markers), up to ~500 ms when only watching a process stay alive. Check the `Arc<AtomicBool>` cancellation token every cycle. Make sure a child cannot outlive Studio: `.kill_on_drop(true)` for tokio children (FFmpeg), the process-tree guard in `native/src/hd/build.rs` for build tools, and `taskkill` by PID for `hl.exe`. FFmpeg and any other long-running child Studio owns goes through `sys::child_job` too (`spawn_ending_with_studio`, or `end_with_studio` for a child already spawned): `kill_on_drop` alone never fires when Studio's process ends (window closed, crash), and the job does (#1496). The game, HLAE, Steam and OBS stay outside the job on purpose (#544, #545); HD builds and Blender use their own process-tree guard.
- **Release builds use `panic = "abort"`.** `catch_unwind` never catches anything in a shipped build, and a panic in the hook DLL takes `hl.exe` down with it. Handle bad input with bounds checks at the read site, not by catching panics. That includes conversions of wire values: `Duration::from_secs_f32` panics on a negative or NaN float, so parsers use the `try_` form and return a parse error (#655).
- **`log::` macros go nowhere.** No logger backend is registered; only `log_markdown` (the activity log) is visible.
- **Every feature logs what it does to the activity log** (`log_markdown` in Rust, `logFrontendEvent` in JS) from its first PR, so a user's log file shows what happened (#873): a line when an action or job starts and one when it ends, with how long it took; counts, not lists (a 5,000-item job logs its start, its end and its failures, not 5,000 lines); paths with `.display()`; every failure with its error. Nothing per frame or per item. Toasts are logged by `toast.js` already (#878), so log what the code did, not what the user was told.
- **Tests that need a real demo:** use `test-fixtures/ci_fixture.dem` (a real POV recording with bots, tracked; see its README) so CI runs them. For more or longer demos, take the path from an env var with the PRE install's `dod\` folder as the fallback (`DOD_ANALYSIS_DEMOS`, `DOD_ROUNDTRIP_DEMO`), never a file in `local/` (it gets cleaned, and #652's test silently lost its four demos that way); such a test is `#[ignore]`d and fails loudly when it finds no demo. Don't add more large demos to the tree without asking.
- **A finding about what demos contain is surveyed across players, never one recorder.** Measure several demos from different players and different matches, not just the user's own (m00cat's): one recorder's settings aren't typical. "POV demos never bob" (#359) rested on one m00cat demo, and 15 of the 24 players in the `solifotw-*` set record with a bob. That set (Frags of the Week, sent in by community players, in the PRE install's `dod\` folder) is the default pool. Say how many demos and players a finding covers.
- **Error text names what failed and prints paths with `.display()`,** not `{:?}`, which quotes them and doubles every backslash (#648).
- **Analyzer cache schema:** bump `analysis::cache::SCHEMA_VERSION` when the cached format changes, and add a step to `analysis/src/cache/migrations.rs` when the new fields can be worked out from the old entry (else the bump re-parses every cached demo). Two open PRs that both bump it do not conflict in git, so whichever merges second must renumber, its migration step too.
- **Highlight detection version:** bump `analysis::highlights::HIGHLIGHTS_VERSION` (and its mirror in `studio/src/scan_version.js`; a test checks they agree) whenever the highlights a scan lists change: `analysis::highlights`, the streak cuts in `kill.rs`, or `native::patch::scanner::capture_streaks`. Each scanned demo saves it, and opening a project offers to rescan the demos below it, carrying their work by kills (`rescan_carry.js`). It is not `SCHEMA_VERSION`, which bumps for any cached field and would offer rescans that change no highlight; a change to what `kill.rs` caches needs both, or the rescan reads the old highlights back out of the analyzer cache. A new field a scan fills goes in `scanIsCurrent` (`scan_version.js`), so demos without it are rescanned too.
- **After resolving a merge conflict in Rust, check that every `fn` in a test module still has its `#[test]`:** keeping both sides of a block whose `#[test]` line was shared context leaves the second function without one, and the test silently stops running (#743).

---

## Domain & Engine Quirks (GoldSrc & HLAE)

- **Frame Order:** `DemoStart` (Type 2) frames must be processed *before* any `ConsoleCommand` (Type 3) frames are written, or the GoldSrc engine reads uninitialized memory.
- **64-byte Command Frames:** Command strings injected per tick must stay strictly under 64 bytes, because a demo's Type-3 `ConsoleCommand` frame carries a fixed `char command[64]` (`dem-patch`'s `parse_console_command` takes exactly 64 bytes). Stagger long absolute paths across multiple ticks. **This is not a `Cbuf_AddTextToBuffer` limit**, as this file and some error strings used to say: GoldSrc's command buffers are 16,384 bytes (`Cbuf_Init`, `hw.dll+0x272b0`), and their "Cbuf_AddTextToBuffer: overflow" message fires at 16 KB, not 64 bytes. The distinction matters because it means the limit is a file-format property and cannot be raised — see `docs/goldsrc_hw_dll_survey.md` §3.1.
- **Packet Integrity:** Never interleave injected frames inside existing `NetworkMessage` payloads. Injected bookmarks/director frames must be written as complete, standalone frames ahead of the original packet to prevent `svc_bad` buffer overflows.
- **Decal Ring:** `r_decals` bounds the rotating decal index and evicts nothing, so lowering it strands every decal above the new limit. Set it exactly once, at demo load, from `init_commands` — never mid-demo, never as an injected `ConsoleCommand` frame (that shifts every later frame ordinal by +1). See `docs/goldsrc_dod_quirks.md`.
- **`client.dll` does not reload between demos** (measured), and `hw.dll` never reloads. `goldsrc-hooks` modules still re-check every frame, which stays correct; only their "between demos" justification was wrong. Evidence and the log-reading trap: `docs/goldsrc_dod_quirks.md`.
- **Command Tiers:** every command a user can type into Initial or Scheduled Commands falls into one of five lists in `native::game_config::cfg_scan` (refused everywhere, refused only when scheduled, warned, or reported as a no-op). Read `cfg_scan.rs` for the current set, never describe it from memory, and see `docs/command_tiers.md` for why each list exists. A new pipeline-internal command the user could reach needs a tier before it ships, mirrored in `studio/src/command_suggest.js`.
- **User Config Files:** The game's own `.cfg` files are the user's. **Detect and warn, never write.** They override nothing the app assumes — a `config.cfg` ending in `exec movie.cfg` can set `mirv_fov` or `r_decals` behind the pipeline entirely. `native/src/game_config/cfg_scan.rs` is read-only by construction; keep it that way. Studio's own commands are the last word: configs are never blocked, and the app never flips `config.cfg`'s read-only attribute (#478). The game's `.res` files are the user's too; the app ships its own in `dod_addon` (needs `-addons`: `resource\GameMenu.res`, `dodstudio_ui\`) or, without `-addons`, `dod\dodstudio_ui`, never over `dod\resource`.
- **Both engine builds:** DoD Studio supports the pre-Anniversary and the 25th Anniversary `hw.dll`. A `goldsrc-hooks` module that touches `hw.dll` carries a per-build table (signature, stolen bytes, offsets; the pattern is `hull_trace_guard.rs`'s `BUILDS`) and a `tools/verify_*_offsets.py` that checks both (`--anniversary`). The 2017 pre-Anniversary build 7561 is best effort: a module maps it when it can (checked against a tester's DLLs with `--build-7561 <folder>`, `goldsrc-hooks/tools/build_7561.py`) and must refuse it when it can't; it is never required. `client.dll` is byte-identical across installs, so client.dll modules need one table. Never drop pre-Anniversary support while adding Anniversary.
- **Console names and setting defaults (`goldsrc-hooks`):** read [`docs/hook_setting_rules.md`](docs/hook_setting_rules.md) before adding or renaming a `ds_` name or choosing a default. In short: every name comes from `console_name!` as `ds_<area>_...`; no name is the whole start of another; a rename gets an `old_names.rs` row; check for a stock cvar or command that already does the job first; a new name goes in `goldsrc-hooks/ui/Commands.txt` (then regenerate `studio/src/console_commands_data.js`) and its default in `goldsrc-hooks/cvar_defaults.tsv`.
- **Stock look by default (#1740, #1822):** anything that changes what a demo looks or sounds like defaults to `0` with its own `ds_` cvar, however much of an improvement it seems. Only crash, stability and function fixes that change neither picture nor sound, Studio's own additions that change neither, settings acting only on files the user installed, and the faults the owner settled (listed in `docs/hook_setting_rules.md`) default to `1`. A new fix that might be such a fault is a #1936 question before it defaults to `1`.
- **Tauri IPC:** Every frontend `invoke()` call in `ipc_bridge.js` must implement a `.catch()` block to prevent swallowed Rust backend errors.
- **Tauri commands off the main thread:** Tauri v2 runs a plain `#[tauri::command] fn` on the main thread, the one that paints the window. A command that touches the disk, the network or other processes is `#[tauri::command(async)]`, or an `async fn` with `spawn_blocking` when it can take seconds (a folder on a cloud drive froze the window ~30 s, #789).
- **Filesystem Picking:** Force the use of `@tauri-apps/plugin-dialog` native pickers instead of text input paths to prevent string escaping vulnerabilities.
- **Visible progress:** Anything a click starts that can take more than about half a second shows it is working the moment it starts, and keeps showing it until it ends — otherwise it looks frozen. Disable the control that started it and show a progress bar with real progress (bytes, frames or items, from backend events throttled to ~33 ms, like `split_progress` or `scan_progress`), with a line saying which step it's on. When the backend can't measure a step, still say which step it is. Never leave a button looking idle while work runs. (#217's Split now first shipped with only "Splitting…" for a whole demo parse.)