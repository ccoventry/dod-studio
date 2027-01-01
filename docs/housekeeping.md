# Housekeeping

A checklist for keeping the repository, its issues and PRs, its docs and the agents' notes clean and current. Anyone can run it, a person or a coding agent. It replaces one-off triage passes with one routine whose results can be compared from pass to pass (#1422).

## When

- **Light pass, at the end of every working session:** branches, worktrees and test files, published pages, the agents' notes, and the lessons of the session (sections 4, 10, 11 and 12's first part), plus whether `main` and the newest release branch were merged back into `dev` (section 9, release drift), and whether every issue filed this session carries an `area:` label (section 2, naming and labels; #2039).
- **Full pass, weekly:** every section below. Nobody has to remember to ask: the main session (the one the owner is talking to; not subagents, reviews or unattended passes) reads the log at the end of section 12 when it starts, and when the last `full` row there is more than 7 days old, its first reply says so in one line and offers the pass (CLAUDE.md, housekeeping bullet). Only full passes are logged. A decline is not logged in the repo, since every row costs a docs PR: it lasts that day only, so the next day asks again.

## Rules for a pass

- **Report first, act after.** A pass reads and proposes. Nothing is closed, merged, deleted, relabelled or retitled until the owner approves, item by item or as a whole list. The exceptions are the agent's own scratch output and its own notes (section 11): it changes those itself and reports what it changed; the caution rule below still applies to the notes, and a note that acts as a rule waits for the owner like everything else (section 11, "Notes that act as rules").
- **One report.** Each section gives its findings with a proposed action each (close, update, file, ask, park, delete, leave). Oldest first, so old work ships before new work.
- **Archive rather than delete when unsure.** Docs go to `docs/archive/`. A PR is closed with its branch kept.
- **Never remove a caution or an open decision** without the owner's OK, whether it sits in a doc, a note or an issue.
- **Measured, not guessed.** Counts come from a command or a script, and the report says which one.

## 1. Pull requests

`python -I tools/agent-kit/pr_board.py` lists open PRs oldest first, with CI, behind/conflict, draft, stacked base, test DLL and "waits on the owner" lines. `python -I tools/agent-kit/pr_files.py --stale-drafts` covers old drafts.

- **Ready:** green, reviewed and tested, with a finished `## Review findings` comment (docs/pr_rules.md). For a `Filed #2273` row, the PR's lines are on the list. Propose a merge order, previewed with `python -I tools/agent-kit/merge_batch.py --dry-run N M` (groups of five; one PR: `merge_train.py --dry-run N`).
- **Behind:** leave it. `merge_train.py` updates each PR as it merges, and updating them all at once only wastes CI (each merge puts the rest behind again).
- **Conflicting:** list the conflicting files and propose who resolves it.
- **Red CI:** name the failing check and its cause, and propose a fix.
- **Stacked on another branch:** no CI runs (CLAUDE.md). Check that local results are posted on the PR.
- **Superseded:** the work shipped elsewhere, or its issue is closed. Propose closing it with the branch kept.
- **Stale drafts and R&D:** propose parking it (a comment saying why and what would revive it) or closing it with the branch kept. Before a PR is closed, its issue carries the current state and a note to merge `dev` into the branch when the work is picked up again.
- **PR text:** the body still matches the branch (test steps, test DLL, `Release note:` line), and the PR is linked to the issues it closes (docs/pr_rules.md, GraphQL link). The PR targets `dev`; its title follows CLAUDE.md (a plain line ending in the issue, no `feat:` prefix); and a PR changing an unreleased PR's feature carries `Supersedes release note:`.

## 2. Issues

`python -I tools/agent-kit/issue_status.py --lint --all-open` lists label and title problems. `python -I tools/agent-kit/issue_status.py --all-open --combined <file>` writes the full audit (the PRs citing each issue, dev commits, branches) to one file.

- **Done but open:** a merged PR finished it. Propose closing it with the PR named. Never the standing lists #1909, #1936 and #2273: remove a stray `on-dev` label or closing link from them instead.
- **`on-dev` label:** decide each one: close it, or say what is left (a standing list: remove the label, as above).
- **Duplicates and overlaps:** propose which one to keep, linking the other.
- **Out-of-date text:** the issue describes code or names that have changed since. Propose an edit.
- **Naming and labels:** titles follow CLAUDE.md (no number; only `[R&D]` as a prefix, `[Chore]` is the Task type, #2087), every issue has an issue type (Bug, Feature or Task; `[R&D]` issues stay untyped) and an `area:` label. `issue_status.py --lint` flags a `[Chore]` prefix and a missing type. `tools/agent-kit/issue_types.py` was a one-off bulk run (#2087); afterwards, type a new issue by hand when it is made, and read its dry run rather than applying it, since it would call untyped internal work a Feature.
- **Finished R&D:** an `[R&D]` issue whose finding is written up. Propose closing it, or a follow-up build issue.
- **Every triage decision is written on the issue as it is made:** a kept issue gets a one-line comment with the reason and any priority or label change, a closed one says why and "reopen if it comes back", a moved one names where it went. An issue the owner only kept, with no note, looks unreviewed to the next pass.
- **Questions go on one list:** the standing question list #1936 (CLAUDE.md). A new question is a line in its first post, never a new issue or a comment; answered lines move to the post's Answered section. An older issue that is only a question for the owner gets a line on #1936 linking it (the list is the one source; the `needs-decision` label is optional); it is answered there, not asked one by one mid-review, and once answered the issue is closed with the answer or becomes the work issue without the label. The standing lists #1936, #1909 and the noticed list #2273 get no triage comment.
- **The noticed list, #2273** (docs/pr_rules.md, "Where an unrelated finding goes"): every line gets a proposed outcome: an issue of its own (it meets the bar in docs/pr_rules.md, "Where an unrelated finding goes", or several lines add up to one piece of work), a comment on an open issue that covers it, stays with why (a fix PR in flight, or the owner keeps it), or dropped with a reason; a line whose fix PR merged is removed. Once the owner approves and each outcome is done (the issue filed, the comment posted), the lines the report covered are removed, and lines added since stay for the next pass; dropped lines need no record beyond the post's edit history.
- **Issues filed against the rule:** each issue opened since the last full pass from a `Filed #n` row, a test run or an audit that docs/pr_rules.md, "Where an unrelated finding goes" would have put on the noticed list, or that duplicates an open issue. Propose folding it into the list or the older issue.
- **Test-only issues:** an issue that only holds game or app checks from a PR merged before the test-before-merge rule goes into the standing test checklist (#1909) and closes with a link to its line (docs/pr_rules.md, "Test steps run before merge"); one from a PR merged since is listed in the report as a breach.
- **Private details:** `source-checks/tests/private_paths.rs` covers tracked files only. Scan the week's issue and PR bodies and comments for a real user folder, email or machine name.

## 3. Decisions and specs

- **Waiting on a decision:** one list, #1936, across PRs, issues and the agents' notes, oldest first. Each item gets the question in one line, the options, and a recommendation. A question found in a PR, an issue, a doc or an agent's notes and not yet on #1936 is added as a line (open questions in docs such as `docs/versioning_and_releases.md` are on it too). Every full pass lists, in its report, the answered lines it will clear from #1936's Answered section, and clears them only after checking that each answer's work has its issue or PR, or that a no-work answer is written where it lasts (CLAUDE.md).
- **Not ready to start:** an issue too vague to work on gets a spec proposal: goal, scope, what is out of scope, how it will be tested, open questions.
- **Missing issues:** work deliberately deferred and written down only in a PR comment or an agent's notes. Propose filing it (CLAUDE.md: file only deferred work, not finished fixes). Review findings are swept by the next bullet, so each is listed once.
- **Review findings without an outcome:** for each PR merged since the last full pass, read its `## Review findings` comment, which is the record (docs/pr_rules.md, "Every review finding gets an outcome before merge"). The review files agents write under `local\` are extra, readable only on the machine that holds them, and zipped after two weeks (section 4). List each PR merged without the comment (or with the check waived), each finding whose Outcome is not one of the three forms, each `Filed #n` that is about the PR's own change rather than an unrelated problem, each merged PR still on #1909's in-front list, each test-step row that does not say what was seen, each `Filed #n` whose issue or PR was not open when the PR merged or was closed since without the work (the merge train checks the form, not the issue; for `Filed #1936`, find the line naming that PR in the post, its Answered section or its edit history; for `Filed #2273`, find as many lines naming that PR as the row says, in the post or its edit history, and for one marked `(already listed)` a line from any source that covers it), and each "No effect" whose reason could change behaviour, docs or tests (a missing test or a rare case is never "no effect"). Propose a fix or an issue for each.

## 4. Branches, worktrees and test files

- **Remote branches** whose PR merged (head branches auto-delete on merge; the rest linger). Propose deleting them, with a list of the PRs. Keep:
  - a branch whose PR was closed unmerged (rules above);
  - any branch an open PR is stacked on (deleting it closes those PRs, CLAUDE.md);
  - `experimental/xash-transcode` (a historical record, CLAUDE.md);
  - `release/X.Y.Z` branches (a patch to that release starts from one).
- **Local branches** with no remote and no open PR, and local copies left behind their remote.
- **Worktrees:** `git worktree list`. Remove each whose PR merged, together with its own `CARGO_TARGET_DIR`. Also list each `CARGO_TARGET_DIR` folder whose worktree is already gone (they hold gigabytes each): removing a worktree removes its target folder in the same step. Before removing one, search the owner's other repos for its path: another project's notes or tools may use a build in it.
- **Test files:** test DLL folders under `local\test-<n>\` whose PR merged, except the one Studio's hook DLL setting (Configuration -> Paths, `goldsrc_hooks_dll_path`) points into: when that file is gone, `PatchSettings::goldsrc_hooks_dll` falls back without a word to the DLL bundled beside Studio, so the owner's next game runs a different hook than they think. Also test output folders, and scratch files left beside the repo. `local\` and test folders are machine-specific, so this part runs on the machine that holds them.
- **`local\` holds only what CLAUDE.md lists** (test DLLs, review stills, the demos tests read, the unattended pass's files, reference data). Propose for each top-level item outside that list: move it to the test folder, or delete it. Also flag:
  - folders named after an issue or PR that has closed or merged, and backups of install files taken before a test whose PR is done;
  - demos that are copies of a library demo (same size and checksum; a name alone isn't proof), except the ones in `local\demos\` a test or tool still reads by name;
  - review stills of finished work: ask the owner before deleting them, and say when a doc still cites them (`git grep review-images docs`);
  - a comment, doc or note that cites a file under `local\` other than a review still (CLAUDE.md: move what it relies on into `docs/`).
- **Unattended pass files:** zip `local\unattended\results-*`, `BRIEF-*` copies and one-off scripts older than two weeks into one `archive-<from>-to-<to>.zip` there, check the zip's file count against the originals, then delete them. Keep `BRIEF.md`, `game_lock.py`, its queue, and any file a note still points at (update the note when the file moves into a zip).
- **Leftover agent state:** the merge train's queue (`python -I tools/agent-kit/merge_train.py status`), a group merge that stopped (an open PR from a `batch/*` branch, the worktree `wt-merge-batch` beside the main checkout, or a `wt-merge-batch-old-*` a clean-up could not delete), a game lock left held (`tools/agent-kit/game_lock.py`), the agent-kit cache folder, and `git stash list`.
- **Free space:** report free GB on the build drive and the size of each `target` folder. A full drive fails tests that check for room before they run.

## 5. Docs

- Every file in `docs/` has a line in `docs/README.md`.
- A plan whose work is done moves to `docs/archive/`.
- `features.md` matches what has shipped. A merged feature missing from it is added, and a removed one is taken out.
- After a rename, grep docs, READMEs, `goldsrc-hooks/ui/Commands.txt`, `goldsrc-hooks/tools/` and comments for the old name (CLAUDE.md, renames).
- Counts and snapshot numbers in docs ("about 175 sites", "56 files") are re-measured, or reworded so they don't go stale.
- Comments and ceiling reasons that cite an issue now closed or renamed (`CEILINGS` reasons, "until #N" comments) are updated.

## 6. CLAUDE.md and agent instructions

- **Still true:** each rule still matches the code and the workflow. A rule the code has outgrown is fixed or removed.
- **Repeated rules** are kept in one place. CLAUDE.md points to `coding_standards.md` and other docs rather than copying them.
- **Tool-checkable rules** move to a test or a lint when possible (coding standards, "Checked by tools").
- **Length:** instruction files help with conventions an agent can't guess and cost context for everything else (coding standards, the paragraph before Sources). A section that grows long is a prompt to move its detail into a doc.

## 7. Coding standards: trend

`coding_standards.md` is mostly checked in review: each PR's review checks the diff against it and lists breaches separately from bugs. This section tracks whether the code as a whole is moving the right way. Re-measure each full pass. The workspace build needs the hook DLL first in a fresh worktree (CLAUDE.md, build traps). The `let _ =` count comes from `tools/agent-kit/let_discards.py`, so every pass counts it the same way (#2037). Keep the other counting scripts beside the pass's report, not in a worktree that gets removed, so the next pass reuses them and its numbers compare.

| Measure | How |
|---|---|
| Functions over Clippy's `cognitive_complexity` threshold | `rustup run 1.98.1 cargo clippy --workspace --all-targets -- -A clippy::all -W clippy::cognitive_complexity`. Report two numbers: all, and outside `examples/`. |
| Files over the size prompt | Rust files over about 1,000 non-test lines (all lines less each top-level test module's own, under `#[cfg(test)]` or `#[cfg(all(test, ..))]`: an inline `mod x {` through its closing `}` and a `mod x;` its declaration, wherever it sits; skipping `tests.rs` and `*_tests.rs`; the rule `source-checks/tests/source_tree`'s `non_test_lines` uses) and JS files in `studio/src` over 600. Also list any ceiling raised since the last pass in `file_ceilings.rs`, `file_ceilings.test.js` or `main.js`'s `BUDGET`. JavaScript counts the files directly in `studio/src`, tests included; files in its subfolders (`strings/`) are held by their ceilings in `file_ceilings.test.js` instead. List the Python tools over about 1,000 lines beside the row, `test_*.py` left out; the row's numbers are Rust and JavaScript only. |
| `String` errors in `native` | grep `, String>` in `native/src/**/*.rs`, non-test lines (#1382). |
| `let _ =` with no comment that isn't a send, emit or removal | `python -I tools/agent-kit/let_discards.py` (`--list` for each `file:line`): `let _ =` in `*.rs` outside tests, sends, emits and removals (`remove_file`, `remove_dir`, `remove_dir_all`), whoever's file it is, dropped, the rest counted when no comment sits on or above the line (coding standards, section 5; the script's docstring gives the exact rule). |
| ESLint `max-params` warnings | `npm run lint` in `studio/`. |
| Files whose inline tests should move to a sibling file | Files over 1,000 lines in total whose non-test lines are under 1,000 (#1380). |

**Codebase audit against `coding_standards.md`, every full pass:** the numbers above track a few rules; this step checks the rest. Go through every rule in `coding_standards.md` (and the CLAUDE.md rules it relies on) against the whole codebase, skipping the rules counted above and those a test or lint already enforces. For each rule with breaches, give the count (with the command), up to 5 examples as `file:line`, and one proposed action: one fix issue for all of that rule's breaches, or a comment on that rule's open issue (never one per breach; an owner-approved audit issue is an exception to the noticed list's bar), a test or lint that could enforce it, or leave with why. List rules the code has outgrown for section 6. Run it right after the numbers above, before the report is written: it uses the same build, and its findings feed sections 3 (missing issues) and 12 (found late) of the same report.

When a list gets short, propose turning it into a CI gate (coding standards, "Candidates, not yet turned on"). Lint rules change only with the owner's OK. The new row goes in a docs PR (`Release note: none`), with the date in the Pass column, since it dates a measurement.

| Pass | Complexity (all / outside examples) | Files over prompt | `String` errors | Uncommented `let _ =` | `max-params` | Tests to move |
|---|---|---|---|---|---|---|
| 2026-11-16 | 24 / 12 | Rust 21, JS 11 (32) | 168 | 87 | 8 | 26 |
| 2026-11-29 | 24 / 12 | Rust 20, JS 10 (30) | 179 | 69 | 8 | 6 |
| 2026-12-06 | 24 / 12 | Rust 24, JS 10 (34) | 183 | 128 | 8 | 7 |
| 2026-12-13 | 27 / 14 | Rust 24, JS 12 (36) | 183 | 130 | 8 | 8 |
| 2026-12-19 | 27 / 14 | Rust 25, JS 12 (37) | 185 | 131 | 8 | 11 |
| 2026-12-26 | 26 / 13 | Rust 26, JS 16 (42) | 197 | 139 | 11 | 10 |

The 2026-12-06 `let _ =` count is the first one made by a script, a one-off kept outside the repo that applies the rule in the table above (non-test lines, sends, emits and removals of our own files dropped, no comment on or above the line; 20 of the 128 are bare `let _ = x;` silencers). The earlier counts were made by hand, so the jump is not a trend. The 2026-12-13 counts use the same scripts as 2026-12-06; its JS 12 includes one test file (`queue_covered_demos.test.js`), 11 without it. Those scripts were lost with their worktree, so the 2026-12-19 counts come from rewrites of the same rules (JS 12 again with that test file); `let _ =` may differ by a few from the old script's. From the next pass `let _ =` comes from `tools/agent-kit/let_discards.py`, which reads the trees those three passes measured (each pass PR's base commit) as 136, 139 and 140: eight or nine over the recorded 128, 130 and 131, and the same 20 bare silencers as 2026-12-06. It counts a few the one-off may not have: a socket's `send_to` and `send_when_ready` (writes, not sends to a receiver that may be gone) and a discard whose only comment sits inside its brackets. So its first row is about nine higher by the counting, not by the code.

## 8. CI and tests

- **Wall-clock:** compare the longest job against the target in docs/ci_rules.md ("Changing CI"): `gh run list --branch dev --workflow ci.yml --limit 5`, then `gh run view <id> --json jobs`.
- **Flaky tests:** a check that failed and then passed on a re-run with no change. Propose a fix, an issue, or a noticed-list line (docs/pr_rules.md, "Where an unrelated finding goes").
- **Skipped areas:** the `changes` job still lists every path a job reads (`.github/scripts/ci_changes.py`).
- **Rulesets:** the required-check names in both rulesets (`dev-protection`, `main-protection`) still match the jobs' `name:`s.
- **Caches:** `gh cache list`. Caches saved from PRs evict dev's (docs/ci_rules.md).
- **Ignored tests:** `#[ignore]`d tests never run in CI, except the FFmpeg ones when `native/` changes (#1687), so the pass runs every one of them, in every crate (#2159), but the few below. Build the hook DLL first (`cargo build --release --locked -p goldsrc-hooks --target i686-pc-windows-msvc --lib`): `--workspace` builds `desktop-studio`, whose build refuses to start without `target\i686-pc-windows-msvc\release\dodstudio_goldsrc_hooks.dll`, in a worktree its own `target\` (CLAUDE.md, Build traps). Then run three commands, each on its own:
  1. Everything but the hook's: `cargo test --release --locked --no-fail-fast --workspace --exclude goldsrc-hooks --lib --bins --tests -- --ignored --skip regenerate_fixture --skip wmi_late_start --skip a_confinement_left_behind_is_lifted --skip downloads_and_unpacks_everything_for_real --skip downloads_a_working_python_for_real` (`--lib --bins --tests` skips building the R&D examples, which hold no tests, as CI's test jobs do; `--no-fail-fast` runs every crate's tests past the first crate with a failure, where cargo otherwise stops: without it the 2026-12-21 run stopped after `analysis`, 20 of 68 tests, #2159).
  2. The hook's, as 32-bit like the shipped DLL and CI's `Hooks 32-bit` job (`streaks.rs`'s `a_real_demo_is_analysed` is there to show a long demo fits a 32-bit process): `cargo test --release --locked -p goldsrc-hooks --target i686-pc-windows-msvc --lib -- --ignored`.
  3. `wmi_late_start`'s, alone every time, since it fails whenever another WMI launch runs beside it: `cargo test --release --locked -p native --lib wmi_late_start -- --ignored`.

  Left out, for a person to run by hand: `regenerate_fixture` rewrites the tracked `dem-patch/src/tests/demotest.dem`; `cursor_clip`'s `a_confinement_left_behind_is_lifted` confines the real pointer to a corner, where it stays if an assert fails before the release, and fails while anything else (a fullscreen game) holds a clip; `hd::setup`'s `downloads_and_unpacks_everything_for_real` and `downloads_a_working_python_for_real` download about 250 MB from outside servers and run the downloaded Python. Each test's `#[ignore = "..."]` says what it needs (`source-checks/tests/test_attribute_scan.rs` refuses one without): the variable that points it at its input and the fallback, most often the PRE install's `dod` folder (`DOD_ANALYSIS_DEMOS` / `DOD_ROUNDTRIP_DEMO` and the like, CLAUDE.md, tests that need a real demo); the FFmpeg ones need `DODSTUDIO_TEST_FFMPEG` (or ffmpeg on PATH, except `render_exit`, which needs the path; the old name `DOD_FFMPEG` still works, with a warning, #2019). A test that fails only because its input isn't on this PC says so in its message: report it as not run, not as broken. Report the rest as failures. Afterwards `git status` is clean.

## 9. Dependencies and releases

Report only. Upgrades are their own PRs.

- **Security:** `gh api --paginate "repos/{owner}/{repo}/dependabot/alerts?state=open"`, and `npm audit` in `studio/`. For Rust crates, read the newest runs of the `Dependency audit` workflow (`.github/workflows/dependency_audit.yml`: every PR, dev push and Monday, #2171); a red one is an alert, and a warning listed in `.cargo/audit.toml` whose reason no longer holds is one too. Every open alert gets a proposed outcome in the report: the open PR that fixes it (or a proposed upgrade PR), an issue to file, or a dismissal with the reason (the owner dismisses). Dependabot security updates are off for this repo, so no fix PR appears on its own.
- **Security, reports and the code scan:** open private reports with `gh api "repos/{owner}/{repo}/security-advisories?state=triage"`, and accepted ones still waiting for a fix with `?state=draft` (`SECURITY.md` sends people there), and what CodeQL found on dev with `gh api --paginate "repos/{owner}/{repo}/code-scanning/alerts?ref=refs/heads/dev&state=open"`. Each gets a proposed outcome, as above; a private report is raised with the owner at once, not kept for the report, and nothing about it goes in a public issue or PR before its fix is out. Check too that the `Code scan` workflow (`.github/workflows/code_scan.yml`, Sundays) ran and is green: it starts with the first stable release that carries it, since GitHub runs a schedule only from `main`, and this repo being a fork, GitHub can leave it off until someone presses "Enable workflow" on its Actions page.
- **Dependabot version updates** (`.github/dependabot.yml`, monthly: GitHub runs it on the 1st of each month):
  - **Did it run?** Its update jobs are the runs of the `Dependabot Updates` workflow: `gh api "repos/{owner}/{repo}/actions/runs?event=dynamic" --jq '.workflow_runs[] | select(.path == "dynamic/dependabot/dependabot-updates") | [.name, .conclusion, .created_at] | @tsv'`. An empty list means it has never run. `Graph Update` runs under the same `event=dynamic` are the dependency graph and do not count. Also list its PRs: `gh pr list --state all --author "app/dependabot"`.
  - **Does the config validate?** Config errors show only on the web page, Insights → Dependency graph → Dependabot (`https://github.com/{owner}/{repo}/network/updates`); no API gives them (each job's own log is there with `gh run view <run id> --log`). When the command shows no successful run since the last 1st of the month, or a failed one, the report asks the owner to look at that page. A successful run since then means the config parsed.
  - **This repo is a fork,** and GitHub leaves version updates off on a fork until they are turned on (the Enable Dependabot button on that page). They were turned on on 2026-12-09, and the first runs came within a minute.
  - **What it leaves to us:** the Rust version CI pins (`dtolnay/rust-toolchain`, ignored in the config: its first PR, #1961, asked for a Rust that doesn't exist), and `Swatinem/rust-cache` where a workflow pins it by commit: the 2026-12-09 run read that action as version 2, up to date, with the commit pins at v2.9.2 and v2.9.3 out. Compare both with their latest release by hand.
  - No run since the last 1st of the month, a failed run, a config error, or a Dependabot PR nobody has looked at is a finding.
- **Outdated:** `npm outdated` in `studio/`, and `cargo outdated` if it is installed. List crates and packages far behind their latest release, with what upgrading would take.
- **Unused dependencies** (#2174): `cargo machete` in the repo root lists each crate's dependencies that none of its source files names. It reads the source text without building anything, so it covers the Windows-only crates from any machine, but it reads only each crate's `[dependencies]` table: a crate's `[target.*.dependencies]`, `[dev-dependencies]` and `[build-dependencies]` are never listed, used or not. Check those by hand: for each name there, search the crate's `src/`, `tests/`, `examples/`, `benches/` and `build.rs` for it with dashes written as underscores; one with no hit goes in the report like one machete lists. Install it with the Rust CI pins (`rustup run 1.98.1 cargo install cargo-machete --locked`), since 0.10 doesn't build on older releases. It exits 1 whenever it lists something: that is its report, not a failure; 2 is an error, and the step didn't run. Leave out `--with-metadata`, which can rewrite `Cargo.lock`. Every crate it lists gets a proposed outcome in the report: a removal PR, or kept with the reason. It can't tell a dependency kept only to switch on another crate's feature: `flate2` in `native` and `hl-demo-auditor` is there for `zip`'s DEFLATE backend, as their `Cargo.toml` comments say. Nothing is removed in the pass itself.
- **Third-party tools** users install themselves (FFmpeg, HLAE, OBS, Blender): any feature known to depend on one version's behaviour, and whether the activity log records the version (#1492). Raise `TESTED_VERSION` in `native/src/hlae_release.rs` once a batch with a newer HLAE has captured and rendered well: the Setup page tells users that number.
- **Release drift:** what is on `dev` but not on `main`, merged PRs missing a `Release note:` line, and whether `main` and the newest release branch have been merged back into `dev` (`git log origin/dev..origin/main` and `git log origin/dev..origin/release/X.Y.Z` list nothing; docs/versioning_and_releases.md). The light pass checks this last one too.

## 10. Published pages

Pages published outside the repo for the team (test queues, specs, dashboards): republish each one that has gone stale, or retire it.

## 11. The agents' notes

Coding agents keep their own notes between sessions (Claude Code's memory). They live outside the repository, so this section is run by the agent on the machine that holds them. It reports what it changed in one list.

- **Where things live:**
  - repo-wide rules go in CLAUDE.md or a doc;
  - one person's or one machine's rules go in their `CLAUDE.local.md`;
  - everything else stays in the notes.
  - A note that holds a repo-wide rule or an engine fact moves into CLAUDE.md or the matching `docs/` file, leaving no copy behind, except a note that acts as a rule (below).
  - A rule in CLAUDE.md, `docs/` or `tools/agent-kit/` that is about one person (their hours, accounts, machine, how they like to be told, their merge permissions) moves to their `CLAUDE.local.md` too.
- **No duplicates:** for each note, grep CLAUDE.md, `CLAUDE.local.md` and `docs/` for its key term (a command, cvar, file name or issue number). If the rule is already there, delete the note, or cut it to a one-line pointer, except a note that acts as a rule (below).
- **What stays, and for how long:**
  - **Session status** (what is running, what waits on whom): finished sections are removed. Anything older than a week that is still open is kept as one line, and its detail moves to an archive file.
  - **Lessons and preferences:** kept. Two notes that say the same thing are merged; a note proved wrong is fixed or deleted, except a note that acts as a rule (below).
  - **Pointers** (paths, PR numbers, test folders): removed once the thing is merged, closed or deleted.
- **Check before trusting:** a note that names a file, a flag, a PR or a path is checked against the repo before it is acted on or repeated. At the end of a session, re-check each note the session relied on.
- **Size prompts:** the notes' index over about 100 lines, or the session-status note over about 150, is a prompt to prune. It is not a hard limit.
- **Notes that act as rules (full pass):** the notes are written by the agents as they work, so a standing instruction can land in them without anyone reviewing it, and every later session follows it. A note that sets a standing rule for later sessions (session status and pointers aside, which the bullets above still prune) is left to this list: the light pass and the bullets above do not move, merge, cut or delete it. List every notes folder the agents on the machine use (Claude Code keeps them in a `memory` folder inside the user's `.claude/projects/` folder, one per project; depending on the version, a worktree or a folder a session started in can have its own, and a setting can move them, so list every one that belongs to this repo) and every instruction file outside the repo (`CLAUDE.local.md`, the user-level `CLAUDE.md`). For each such note or line, compare it with CLAUDE.md, the `docs/` files (`pr_rules.md`, `coding_standards.md`, `ci_rules.md` and this checklist first) and the `tools/agent-kit/` briefs, and give it one verdict: contradicts (name the repo rule; a note that relaxes a repo rule only for one person's own sessions is "personal" instead), repeats (name it), belongs in the repo (no repo rule covers it and it holds for anyone working on the project), personal (one person's or one machine's, so it goes in `CLAUDE.local.md`; a personal line that loosens a repo rule names that rule and applies only to that person's own sessions, and it counts only once the owner approves it here, when the line moved into `CLAUDE.local.md` gets this pass's date), or fine as a note. Propose one action each: move, fix, cut to a pointer, delete, or leave. For "contradicts", the action may instead be to change the repo rule, when the note holds the owner's newer decision: that goes on #1936 as a question. Unlike the agent's other note changes, nothing on this list changes until the owner approves it. Until then a note that contradicts the repo is not followed: the repo rule wins (CLAUDE.md, "The repo's rules outrank an agent's notes"). Rules that move into the repo go in one docs PR, reviewed as CLAUDE.md says for every PR.
- **Unfiled work:** deferred items found in the notes go to section 3's "missing issues" list.
- **Backup:** if the notes are mirrored somewhere private, run the mirror after the pass.

## 12. Lessons and this checklist

The process has to learn from its own misses without the owner having to ask for a rules review.

**Every session (light pass):**
- List each correction the owner made this session, and each thing a review or audit found that an existing step should have caught. For each, name where the rule now lives (CLAUDE.md, a `docs/` file, this checklist, a test). A lesson that only exists in an agent's notes is not done.

**Every full pass:**
- **Lessons since the last pass:** the agents' notes added or changed since the last full pass in the log below (lessons and preferences especially). Each one that acts as a rule is listed once, under section 11's "Notes that act as rules"; the rest follow section 11's other bullets. Check that the rules added since the last pass were followed since: a rule broken again needs a check, not more words.
- **What this pass found late:** for each finding of this pass, ask which earlier step (a review, a test, a CI check, a section of this checklist) should have caught it, and propose that change. Things a later session turned up that the last pass missed count too.
- **Did debugging need a log line that wasn't there?** Read the agents' notes and the fix PRs and bug issues since the last pass for a debugging session that lacked an activity-log line, or had one without its duration, path, count or error, and ask the owner once. Each yes becomes a fix in that area (#2142). This is the "could be stronger" case that reading code cannot judge and real debugging shows; `source-checks/tests/command_logging.rs` only catches a file of Tauri commands with no `log_markdown(` call at all (per file, so one logging command covers its file's others).
- **Issue flow:** four numbers since the last pass: issues opened, issues closed, issues open at its end (`gh api` counts), and how many of those opened were named by a `Filed #n` row in a merged PR's findings comment (a script beside the pass's report, like section 7's). The report gives each command; the four numbers go in the log row. More opened than closed in two passes running is a finding: name what filed them, and propose the rule change for section 6.
- **Read the rules end to end** once a month (every fourth pass): CLAUDE.md, this file, `step_back_reviews.md` and `coding_standards.md`, for contradictions, rules nobody follows, and rules a test could enforce (section 6); the agents' notes and `CLAUDE.local.md` are checked every full pass, under section 11, "Notes that act as rules".
- **Log the pass** below, in the same docs PR as its section 7 numbers: the date, `full`, and what changed in the process. Only full passes get a row (a decline is not logged, section "When"). This log, not section 7's table, is the one the session-start check reads.

| Date | Pass | What changed in the process |
|---|---|---|
| 2026-11-29 | full | (pass 2, before this log existed) |
| 2026-12-06 | full | Pass 3. Release drift: main → dev sync now due right after each release and checked in the light pass (PR #1800). Section 4 also lists target folders whose worktree is gone. Section 7 adds a codebase audit against `coding_standards.md` every full pass (the 6 numbers alone missed most rules); the first one filed #1806 to #1813 and reworded the rules the code had outgrown (grab-bag folders, one flag argument, doc comments by crate kind, stale counts). 30 PRs merged 11-29 to 12-02 predate the findings rule (#1631) and carry no findings comment. |
| 2026-12-13 | full | Pass 4 (rules read end to end). All 71 PRs merged since pass 3 carry a findings comment. Seven of the eight issues pass 3's audit filed are closed (all but #1806); `coding_standards.md` now lists the unused-exports test as checked, drops the engine.rs/scanner.rs unwrap debt line, and lets a pure function take facts as bools. Found late: seven PRs merged 12-08 left their test steps as comments on #1909 when the rule moved steps into its post, and the rule change did not sweep them; missing `area:` labels are caught only weekly. Rust tests (native) now take 6-7 min, past the CI target. |
| 2026-12-19 | full | Pass 5. All 52 PRs merged since pass 4 carry a valid findings comment. Longest CI job back to 4-4.6 min (#2103). #1936's Answered section cleared (55 lines) and #1909's merged-PR lines removed; filed #2139 (three tests flaky on dev) and #2140 (real-demo test failures). Section 8 now skips `regenerate_fixture`, which rewrote a tracked file when every ignored test ran. Found late: #1946's feature was missing from `features.md` (its review did not check it); four file ceilings were raised in a week and none lowered, which no step watches between passes; section 7's scripts lived only in a worktree and were lost. |
| 2026-12-26 | full | Pass 6. The one-time sweep of older findings is done and its step removed: 25 issues moved to the noticed list #2273 and 5 folded into others. Issue flow since pass 5: 87 opened, 108 closed, 202 open when counted, before the pass's own closes, 23 of the opened named by a `Filed` row. Found late: of 177 merged PRs, 11 had no findings comment and 46 rows on merged PRs still said `Waiting` (the owner had OK'd that for #2177, #2179, #2191, #2194 and #2197), which `merge_train.py` refuses; settled lines stayed open on #1936 and #1909. `pr_rules.md`, "Merging into `dev`", now covers both. The 2026-12-19 trend row undercounts: the same rules give Rust 26, 193 `String` errors, 140 uncommented `let _ =` and 10 tests to move on that day's tree. |
