# Dev workflow: measurements and what was checked

How work gets from an issue into `dev`: CI, the agents that build and review PRs, the review findings, the test steps and the merge train. The rules themselves live in CLAUDE.md (GitHub Issues & PRs, Changing CI), `.github/workflows/ci.yml` (each job's reason), `tools/agent-kit/README.md` (`merge_train.py`, `review_findings.py`) and `tools/agent-kit/REVIEW_BRIEF.template.md`. This file holds the measurements behind them and what the step-back reviews of this area checked (`step_back_reviews.md`), so the next review starts here.

## The path of a PR

1. An agent builds the change in its own worktree and opens a PR into `dev` (`.github/pull_request_template.md`).
2. CI runs (`ci.yml`): a `changes` job picks the areas the PR touches, then Rust tests in three parts (`native`, `studio`, `rest`), Clippy, Hooks 32-bit, two Playwright e2e shards, Web analyzer and Python, Source checks and Frontend lint, side by side.
3. One full review, then reviews of only what changed (CLAUDE.md, "One full review per PR"); each finding gets an outcome in a `## Review findings` comment, and every test step runs before merge, the ones that need the owner or the game in front through #1909's in-front list.
4. `merge_train.py` merges one PR at a time: update the branch, wait for CI, check the findings comment, merge.

## Measurements (2026-12-17)

Commands: `gh run list` / `gh api .../actions/runs/<id>/jobs` for CI, `gh pr list --state merged --base dev` plus each PR's issue comments for the PR figures.

**CI, last 30 completed runs each of push-to-dev (2026-12-10 to 12-17) and PR (12-16 to 12-17), minutes, median (90th percentile):**

| Job | Push to dev | PR |
|---|---|---|
| Rust tests (native) | 6.4 (7.2) | 6.0 (6.8) |
| Frontend e2e shard 2 | 4.4 (5.1) | 4.7 (5.0) |
| Frontend e2e shard 1 | 4.1 (4.7) | 4.1 (4.7) |
| Rust tests (studio) | 3.6 (4.2) | 3.6 (3.9) |
| Rust tests (rest) | 2.4 (2.6) | 2.3 (2.6) |
| Hooks 32-bit | 2.2 (2.4) | 2.0 (2.3) |
| Clippy | 2.2 (2.6) | 2.2 (2.5) |
| Web analyzer and Python | 1.0 (1.2) | 0.9 (1.1) |
| Whole run, first job start to last job end | 6.7 | 6.3 |

- `Rust tests (native)` is the whole run's critical path. The figures measured on 2026-11-29 (5 dev runs) were 3.4-5.5 min for it and 2.3-3.5 min per e2e shard; both have grown since, and CLAUDE.md's "Changing CI" now carries the table's.
- **After #2103** (native test build at opt-level 0, e2e in 3 shards; two runs of PR #2105, 2026-12-17): `Rust tests (native)` 4.2 and 3.3 min, `Rust tests (studio)` 4.0 and 3.9, e2e shards 2.6-3.3 min (one shard took 6.0 min in the second run), whole run 4.3 and 6.2 (5.1 without that shard). Measured on PR runs, whose Rust cache comes from dev.
- **Where native's time goes** (dev push of 2026-12-17, Rust cache fully restored): restoring the cache 19 s, `cargo test -p native --lib --bins --tests` compiling for 5 min 22 s, the 2,621 tests running in 48 s. About 4 min 48 s of the compile is `native` itself; the crates.io index update and the other workspace crates take the 34 s before it. Swatinem/rust-cache keeps dependencies only, so `native` compiles from scratch on every run.
- **Why it compiles slowly:** `native` builds at `opt-level = 3` in the dev and test profiles (`Cargo.toml`, since 2026-10-03, for the Overviews page in `npm run tauri dev`), and `cargo test --lib --bins --tests` compiles it twice, once as a library for the bins and once as its own test harness, plus 7 bins. Its source grew from about 110,800 lines (2026-11-29) to 125,700 (12-08) and 141,600 (12-17): 28 % in 18 days.
- The e2e shards spend about 30 s on set-up (checkout, Node, `npm ci`, Chromium) and 3-3.5 min in Playwright.

**CI runs and failures, 2026-12-03 to 12-17 (runs and PRs counted up to 07:00 UTC on 12-17, the cut-off of every figure below):** 821 runs (155 pushes to dev, 666 on PRs, while 155 PRs merged). 48 failed: 6 on dev pushes and 42 on PRs. The 42 are the PRs' own failing checks, a run counting under each job that failed: Source checks 19, e2e 11, Clippy 8, Frontend lint 6, Rust tests 6, Hooks 32-bit 4, Web analyzer and Python 2. All 6 failures on dev pushes were single e2e tests, a different one each time, that passed on their PRs (2 in `no-page-scrollbar.spec.js`, one each in `same-highlight.spec.js`, `app-boot.spec.js`, `layout-splits-more.spec.js`, `overviews.spec.js`): about 4 % of dev runs. `playwright.config.js` sets no retries, so a flaky test fails the run. 10 runs were re-run (attempt 2 or later). None of the six e2e flakes has an issue of its own (the open #1801 covers the boot wait only); #2053 (a Rust render-manager test) and #2083 (a web-analyzer download test) were the two other flaky tests filed in this period.

**PRs merged into dev, 2026-12-03 to 12-17 (155 by the cut-off above, the period since every PR carries a findings comment):**

- Open to merge: median 2.5 h, 75th percentile 6.3 h, 90th 16.9 h, longest 121 h.
- Findings comments per PR (one per review round): 1 for 89 PRs, 2 for 40, 3 for 13, 4 for 8, 5 for 4, 6 for 1. So 43 % needed a second round. One-round PRs merged in a median 1.6 h, PRs with two rounds or more in 5.3 h.
- PRs whose findings cite #1909 (a test step that waited on the in-front list): 25, median 7.8 h open, against 1.9 h for the rest. The four longest (59-121 h) each had 4 or 5 rounds and in-front steps.
- 48 PRs merged 11-27 to 12-02 have no findings comment: they predate the rule (housekeeping pass 3).

**Other costs, from the agents' notes:** a first review costs about 150-300k tokens and a changes-only review 120-250k (measured 2026-12-10); 5 PR agents with their reviews hit the 5-hour usage limit twice on 2026-12-08, and 3 agents plus 1 reviewer once on 12-09. Reviews found real bugs in nearly every agent-built PR (2026-10-24: 6 of 9; 2026-11-15: nearly all; those notes are kept outside the repo, so this line is the record), which is why every PR gets one.

## What the 2026-12-17 review checked

Recommendation: a timed spike on the native test build (below). Checked and kept:

- **Review before merge, one full review then only changes:** kept. The rounds cost time, but each later round exists because the earlier one found something; the token cost was already cut by the changes-only rule (2026-12-10).
- **In-front test steps before merge:** kept. They add a median 5.9 h to the 16 % of PRs that have them; the rule exists because about 35 PRs had merged with their game checks open. The cost that remains is the older steps: 41 steps of PRs merged before the rule are still open on #1909, and those of PRs since the last stable release hold the stable channel until each is run or named in the release PR as shipped unchecked (`versioning_and_releases.md`).
- **`merge_train.py` against GitHub's merge queue:** kept. GitHub's merge queue is offered only to repositories owned by an organization, so using it would mean moving the repo (its Pages site, release URLs and the updater's feed with it). The train does the same update-test-merge loop, at one CI run (about 6.5 min) per merge.
- **Larger GitHub runners:** not tried. They are billed per minute, while the 4-core Windows runners are free for a public repo.
- **sccache or a shared compile cache:** not tried. It would only save `native`'s compile on runs that do not change `native` or the crates under it, and how many PRs those are was not measured.

## Open spike

Compile `native`'s test harness at a lower optimisation level in CI (opt-level 1, then 0), keeping opt-level 3 for the library the bins and Studio use, and add a third e2e shard. Measured over three runs each against today's setup: the job times, the test run time (48 s today) and any test that slows past its timeout. Passes if the whole run drops below 5 min with no test slower than 3x. Its result goes here.
