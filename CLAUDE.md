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
- **`web-analyzer/`** — `analysis` compiled to `wasm32-unknown-unknown`, deployed to GitHub Pages on every push to `main` (`.github/workflows/deploy_web.yml`). Static frontend lives in `www/`.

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
- **Renaming a feature, tab, setting or command:** grep comments, `docs/`, READMEs, `goldsrc-hooks/ui/Commands.txt` and `goldsrc-hooks/tools/` for the old name in the same PR. Most wrong comments found by the 2026-10 audits were left behind by a rename (#653: "Killstreaks" → Highlights).
- **A comment or doc never relies on a file in `local/`:** nobody else has it, so the reasoning or measurement it cites goes in `docs/` (or the comment itself) in the same PR. A `local\review-images\` still may be cited as extra evidence, named as kept out of the repo.
- **A new file in `docs/` gets a line in `docs/README.md`.** A plan that's done moves to `docs/archive/` (#638, #642).
- **Housekeeping follows [`docs/housekeeping.md`](docs/housekeeping.md)** (#1422): a light pass at the end of a session, a full one weekly, and a report the owner approves before anything is closed, merged or deleted. When the main session (the one the owner is talking to, not a subagent, review or unattended pass) starts, it reads the pass log at the end of `docs/housekeeping.md`; if the last `full` row is more than 7 days old, its first reply says so in one line and offers the full pass, unless the owner already declined it today. A decline is not logged in the repo: it is kept on the owner's machine for that day only (housekeeping, "When").
- **SteamIDs and player names are fine in tests, fixtures and docs:** they are public, shown on every server a player joins, and every real demo carries them. Keep local filesystem paths out (`C:\Users\<name>\…`); use a made-up path.
- **The repo is public: private details never go into a commit, PR or issue text, or a comment:** real local paths (use a made-up one like `C:\Users\<name>\…`), personal email addresses (commits use the GitHub noreply address), and other machines' names or private drive layouts. Each person keeps their own private list of what to avoid in their `CLAUDE.local.md`. `source-checks/tests/private_paths.rs` fails CI on a real Windows user folder in any tracked text file.

### Terminal & Shell Rules
- **Diagnostics:** Never output raw compiler logs. Provide concise, single-sentence failure summaries and direct mechanical fixes.

### GitHub Issues & PRs
- **Every PR targets `dev`** — always pass `gh pr create -B dev`. `main` is the default branch, so omitting `-B` opens the PR against `main`, which is how #325 skipped `dev`. The only PR into `main` is a `dev` → `main` release; the `Main only from dev` check refuses anything else. When syncing `main` back into `dev`, use a merge commit, never squash (#340 → #341).
- **Every PR body starts with a `Release note:` line** (`.github/pull_request_template.md`): one plain-language line for players, not developers, optionally prefixed `New:`, `Fixed:` or `Changed:`; write `none` for internal work (CI, tests, refactors, docs). The release workflows build the release notes from these lines (`docs/versioning_and_releases.md`). A PR that renames or changes something an unreleased PR added also carries `Supersedes release note: #NN, #NN`, so the release drops those PRs' now-wrong notes in favour of this one.
- **Names** (subagents too; check before `gh pr create` / `gh issue create`):
  - **Branch:** `<type>/<short-slug>-<issue>`, type one of `feat`, `fix`, `chore`, `docs`, `ci`, `test`, `rnd`. Example: `feat/render-multiselect-70`. Leave the number off only when there is no issue.
  - **PR title:** one plain-language line saying what changes for someone using the app, not how the code changed, ending with the issue in brackets: `(#NN)` when it closes it, `(part of #NN)` when it doesn't, `(#703, #463)` for several. No `feat:` / `fix(scope):` prefixes. R&D PRs start with `R&D: `. Example: `Render tab: tick takes and render, retry or delete just those (#70)`.
  - **Issue title:** the problem or the goal in plain words, no number. `[R&D]` in front for research whose outcome is a finding, `[Chore]` for internal work. The area goes in an `area:` label, not a `[Capture Studio]`-style prefix.
- **After creating a PR**, check whether a GitHub issue already exists for the same work. If one does, link it to the PR via GraphQL, not just a `Closes #NN` line in the PR body — that text alone does not populate the issue's `closedByPullRequestsReferences`, so a "yes there's a PR" check on the issue can miss it:
      PR_ID=$(gh api repos/<owner>/<repo>/pulls/<pr-number> --jq .node_id)
      ISSUE_ID=$(gh api repos/<owner>/<repo>/issues/<issue-number> --jq .node_id)
      gh api graphql -f query='
        mutation($prId: ID!, $issueId: ID!) {
          addCloseIssueReferences(input: {issueId: $issueId, pullRequestIds: [$prId]}) {
            clientMutationId
          }
        }' -f prId="$PR_ID" -f issueId="$ISSUE_ID"
  Still include `Closes #NN` in the PR body too — the GraphQL call is in addition to that, not a replacement for it.
- **Issues close when their PR merges into `dev`**, not at release — `close_issues_on_dev.yml` does it from that same link data, since GitHub's own keywords only fire on the default branch (`main`). `[R&D]` issues and bare `(#NN)` commit-subject matches get the `on-dev` label instead, for a human call. So only link a PR as closing an issue when it finishes it; for partial work write "Part of #NN", which links nothing.
- **Before starting an issue**, search open PRs for it (`gh pr list -S "#NN"`) and grep open PR bodies: a PR's title often hides which issues it closes.
- **Merging into `dev`:** the ruleset requires the branch to be up to date, so `gh pr update-branch N`, wait for CI, then merge, one PR at a time (each merge puts the rest behind). `python -I tools/agent-kit/merge_train.py N M ...` runs that loop over a list of PRs and stops at the first red check, conflict, timeout or missing or unfinished `## Review findings` comment (`--dry-run` first; it lists every PR whose comment is missing). A PR stacked on another feature branch gets no CI (`ci.yml` only runs for PRs into `dev`/`main`): say so on the PR and post local results. Head branches auto-delete on merge and GitHub retargets stacked PRs, but a manual `git push --delete` of a base branch closes the PRs stacked on it.
- **Do not create an issue after every PR as a matter of habit.** A PR that fixes something noticed and resolved in the same pass needs no separate paper trail — the PR description already is that record, and an issue closed minutes later by the very PR that created it is noise. Only file one for work you are deliberately *not* doing right now: something noticed but out of scope for the current PR, or a fix knowingly deferred rather than made. That is the actual signal — deferral, not the mere absence of a pre-existing issue.
- **Every review finding gets an outcome before merge.** Severity never decides it: a low, a nit, a rare edge case or a missing test gets one of the same three outcomes as a high one ("low", "nit" and "owner's call" are severities, not outcomes; three lows from #1613's review sat as a PR note). Each outcome takes one of three forms, written so `tools/agent-kit/merge_train.py` can check them:
  - `Fixed in <commit>: <what>, test <name>`: the hash (7 or more characters) is one of this PR's own commits, and several are written `Fixed in <a>, <b>: <what>`. A finding that another open PR fixes is `Filed #<that PR>`;
  - `Filed #<n>`: a new issue, or a comment on an issue that is still **open** (never a closed issue or a merged PR). A finding that needs the owner's decision is filed as an issue that asks the question;
  - `No effect: <reason>`: one sentence (three words or more, not a severity or "TBD") on why it cannot change behaviour, output, logs, docs, tests or future safety.

    Write the outcome as plain text at the start of the cell: no bold, link or backticks around it, and not `Fixed in commit <hash>` or `Filed as #<n>`; the checker refuses those.
  - **Before asking to merge, post the findings comment on the PR.** Its first line is exactly `## Review findings`. Then either the single word `none` and nothing else (the review found nothing), or one table that holds every finding, standards breaches and each "not tested" step of the review included, with notes before it and only plain notes after it (no second table, list or code block):

        | # | Finding | Severity | Outcome |
        |---|---|---|---|
        | 1 | The newest comment is picked by position | high | Fixed in 1a2b3c4: sorted by time, test test_order_is_by_time_not_by_position |
        | 2 | A bot's comment counts | low | Filed #1700 |

    Exactly these four columns, one row per finding, every cell filled (a `|` inside a cell is written `\|`). A later round posts a new comment in the same exact form: the newest comment with any findings heading counts, so a newer one headed `## Review findings (round 2)` or `### Review findings` stops the check. Only issue comments by the owner, members and collaborators count, never review bodies or hidden comments. No findings comment, no merge request: `merge_train.py` stops at a PR without a finished one.
  - **Waiving the check** (`merge_train.py --skip-findings-check N`) is the owner's call only, said in that conversation, with the reason posted on the PR; the usual case is a PR that had no review (a `main` → `dev` sync). An agent never waives it on its own.
  - **An agent's "dropped", "already fixed" or "duplicate" list is checked item by item** against the code before it is reported or acted on.
  - **Review prompts start from `tools/agent-kit/REVIEW_BRIEF.template.md`:** every finding is reported as something to fix or test, and each "not tested" item becomes a numbered test step, which gets its own row in the findings table (run it and fix what it finds, or file it).
- **When the owner corrects a mistake, the lesson goes to its home in the same session:** CLAUDE.md, the matching `docs/` file or `docs/housekeeping.md`, not only an agent's private notes, and the reply names where it went. See `docs/housekeeping.md` section 12.

### Changing CI (`.github/workflows/`, rulesets)
Keep checks thorough and wall-clock short; the reasons live as comments in `ci.yml` (#346, #348, #334, #654).
- **New checks go in their own parallel job**, not appended to an existing one: CI time is the longest job (`Rust tests (native)` at 3.4-5.5 min, e2e at 2.3-3.5 min per shard, measured 2026-11-29 over 5 dev runs), not the sum.
- **Cache Rust with `Swatinem/rust-cache`, saved only from dev** (`save-if: github.ref == 'refs/heads/dev'`). A PR can only restore its base branch's cache, so PR-saved caches are dead weight that evicts the useful ones.
- **Every cargo command takes `--locked`.** Test builds set `CARGO_PROFILE_{DEV,TEST}_DEBUG=0`. Clippy and rustfmt stay pinned to the toolchain in `ci.yml`.
- **Prefer prebuilt tools to building them** (`taiki-e/install-action` over `cargo install`), and skip installers that are slow for no gain (Playwright's `--with-deps` on Windows). Don't cache a download that is faster than restoring the cache.
- **Use ubuntu for jobs that don't need Windows.** Anything touching the app, the hooks or `#[cfg(windows)]` code stays on windows.
- **No `paths-ignore` on a workflow with required checks.** A PR it skips never gets the check and can't merge.
- **Skip untouched areas per job, not per workflow.** `ci.yml`'s `changes` job (`.github/scripts/ci_changes.py`) lists what a PR changes, and Rust tests, Clippy, Hooks 32-bit, the e2e shards and Web analyzer and Python each run only when their area did: a job skipped by its `if:` counts as passing a required check, and the two aggregators accept a skip only when `changes` succeeded. Everything runs on the push to dev, on PRs into main, when `changes` fails, and when a PR touches `Cargo.toml`, `Cargo.lock`, `package.json`/lockfile, `.github/`, `rust-toolchain*`, `.cargo/` or `test-fixtures/`. Source checks and Frontend lint (with the Vitest unit tests) always run. A test that reads a file outside its own area (a Rust test reading a `.js` mirror) adds that path to the area's list in `ci_changes.py`.
- **A new required check:** add it to both rulesets (`dev-protection`, `main-protection`) only after the workflow that produces it is on dev, with the exact job `name:`. Put before/after job times in the PR body.

---

## Concurrency, Rust & Memory Constraints

- **WASM Protection:** `web-analyzer` compiles `analysis` (and the `dod`/`dem-patch` parsers under it) to `wasm32-unknown-unknown`, so in those crates keep threads, `std::fs` and `std::process` behind `#[cfg(not(target_arch = "wasm32"))]`. `native` has no wasm32 gates: nothing compiles it for wasm32, and its old egui-build gates were deleted (#634), so don't add any there. A web feature that needs `native` code moves that pure code into a small wasm-safe crate instead. Before deleting anything that looks unused, read the `#[cfg]` lines around it.
- **Hot-Path Locking:** No blocking mutexes in code that runs every game frame (`goldsrc-hooks`: `HUD_Frame`, `HUD_AddEntity`, render detours) or in Tauri event handlers. Use `std::sync::RwLock` for shared lists and atomics/channels for cross-thread signaling.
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
- **Console names (`goldsrc-hooks`):** every name comes from `console_name!` (prefix `ds_`), and the word after the prefix is its area: `spec_`, `hud_`, `view_`, `player_`, `map_`, `sound_`, `demo_`, `capture_`, `ui_`, `hd_`, `debug_` (`docs/dodstudio_commands.md`, #555). Settings are cvars, not commands, named after the action so `1` does what the name says. Don't reinvent stock commands: before adding a `ds_` setting, check whether a stock cvar or command (the game's or HLAE's) already does the job, and test that it does in demo playback; if one does, document the stock one instead (#342 retired `ds_hud_hide_element` for `hud_saytext_internal 0`, `cl_hud_objectives 0` and `hud_deathnotice_time 0`). Studio changes nothing about what a demo looks or sounds like by default (#1740): only a straight fix for a bug defaults to `1` (#467's fix for `gl_spriteblend 0` set before a demo loads, the ESC fix that keeps the viewdemo bar open on the Anniversary build, #369); anything else that changes the picture or the sound defaults to `0`, however much of an improvement it seems, and making a demo show what the recording player saw does not count as a fix. A setting that changes neither (Studio's own windows, how fast a demo loads, the Load Demo list, the review keys) may default to `1`. So may a change that only makes a stock cvar the viewer set work in a demo the way it does live, since the viewer chose that cvar (#1779: `cl_dynamic_xhair` opening the POV crosshair, `hud_fastswitch` keeping the weapon list away, `_ah` deciding the hint box, #1819). Studio's own capture defaults follow the rule too: a fresh install starts with empty Initial Commands and Flush Decals Between Clips off (#1820). A bug fix that changes what a demo looks or sounds like still gets its own cvar to turn it off, defaulting to `1`: a fix can guess wrong on a demo nobody tested, an OFF/ON comparison needs the switch, and someone may want to match clips made before it. Crash and safety guards get none (#1822 adds the missing ones). A past default that breaks this is flipped to opt-in (#1740: `ds_hud_crosshair_pixel_perfect`, so `gl_spriteblend` works as stock; #1770 flips the rest). No name may be the whole start of another (the console's autocomplete swaps it on space). The player chooses what is muted or hidden, so anything someone might want on its own gets its own setting; one setting covers several things only when they serve one goal (#986 split the round-win music from the flag-capture sounds: someone may want the captures but find the music over the top). `ds_spec_match_pov` bundles a lot because anyone who wants an HLTV's first-person view to look like POV wants all of it. Diagnostics go under `ds_debug_`; any fix that makes the spectated view match POV joins `ds_spec_match_pov` rather than adding a cvar, but a bug in how the game draws that HLTV merely shows more often, not a difference in what an HLTV demo records, gets its own cvar (#927's model flicker, `ds_player_fix_model_flicker`). A PR that adds a name must also add it to `goldsrc-hooks/ui/Commands.txt` and regenerate `studio/src/console_commands_data.js` (`goldsrc-hooks/tools/console_names.py`), or tests fail once `dev` is merged in.
- **Tauri IPC:** Every frontend `invoke()` call in `ipc_bridge.js` must implement a `.catch()` block to prevent swallowed Rust backend errors.
- **Tauri commands off the main thread:** Tauri v2 runs a plain `#[tauri::command] fn` on the main thread, the one that paints the window. A command that touches the disk, the network or other processes is `#[tauri::command(async)]`, or an `async fn` with `spawn_blocking` when it can take seconds (a folder on a cloud drive froze the window ~30 s, #789).
- **Filesystem Picking:** Force the use of `@tauri-apps/plugin-dialog` native pickers instead of text input paths to prevent string escaping vulnerabilities.
- **Visible progress:** Anything a click starts that can take more than about half a second shows it is working the moment it starts, and keeps showing it until it ends — otherwise it looks frozen. Disable the control that started it and show a progress bar with real progress (bytes, frames or items, from backend events throttled to ~33 ms, like `split_progress` or `scan_progress`), with a line saying which step it's on. When the backend can't measure a step, still say which step it is. Never leave a button looking idle while work runs. (#217's Split now first shipped with only "Splitting…" for a whole demo parse.)