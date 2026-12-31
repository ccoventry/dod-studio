# Dev workflow: measurements and what was checked

How work gets from an issue into `dev`: CI, the agents that build and review PRs, the review findings, the test steps and the merge train. The rules themselves live in CLAUDE.md (GitHub Issues & PRs, Changing CI), `.github/workflows/ci.yml` (each job's reason), `tools/agent-kit/README.md` (`merge_batch.py`, `merge_train.py`, `review_findings.py`) and `tools/agent-kit/REVIEW_BRIEF.template.md`. This file holds the measurements behind them and what the step-back reviews of this area checked (`step_back_reviews.md`), so the next review starts here.

## The path of a PR

1. An agent builds the change in its own worktree and opens a PR into `dev` (`.github/pull_request_template.md`).
2. CI runs (`ci.yml`; on a draft only its Linux jobs, until its full run is asked for, docs/pr_rules.md): a `changes` job picks the areas the PR touches, then Rust tests in three parts (`native`, `studio`, `rest`), Clippy, Hooks 32-bit, five Playwright e2e shards (`e2e_shard.py`), Web analyzer and Python, HD texture tools tests (not required, #1797), FFmpeg tests on three FFmpeg versions (not required, #1687), Source checks, Frontend lint and Relay tests, side by side.
3. The review loop: one full review by a separate reviewer, then re-checks of only the fixes, at most two fix rounds (docs/pr_rules.md, "The review loop"); each finding gets an outcome in a `## Review findings` comment, and every test step runs before merge, the ones that need the owner, or the game in front when the machine isn't free, through #1909's in-front list.
4. `merge_batch.py` merges approved PRs in groups of five on one branch with one CI run; `merge_train.py` merges one PR at a time: update the branch, wait for CI, check the findings comment, merge. By hand on 2026-12-29, the first group of five took 10 minutes from opening its PR to the merge.

A release has a branch of its own, `release/X.Y.Z`, cut from `dev`; fixes for it are PRs into that branch, merged back into `dev` (docs/versioning_and_releases.md, "Release branches").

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
| HD texture tools tests (added 2026-12-25, #1797) | not on dev yet | 0.3-0.4 (the four runs of #2394, 19-24 s) |
| Whole run, first job start to last job end | 6.7 | 6.3 |

- Before #2103, `Rust tests (native)` was the whole run's critical path. The figures measured on 2026-11-29 (5 dev runs) were 3.4-5.5 min for it and 2.3-3.5 min per e2e shard; both have grown since, and docs/ci_rules.md now carries the table's.
- **After #2103** (native test build at opt-level 0, e2e in 3 shards; three runs of PR #2105, 2026-12-17; whole run = first job start to last job end): `Rust tests (native)` 3.3-4.2 min (cargo finished compiling at 1.5-2 min, the lib test run took 69-80 s), `Rust tests (studio)` 3.6-4.0, e2e shards 2.5-3.7 min (Playwright 1.8-3.0 min), whole run 4.5, 6.2 and 4.6. The critical path is now studio and native tied, then the slowest e2e shard. One shard took 5.9 min in the second run: 2.5 min of it was set-up (setup-node 78 s, Chromium download 73 s), Playwright itself ran 3.0 min. Measured on PR runs, whose Rust cache comes from dev.
- **On dev after #2103** (every push run from PR #2105's merge to the end of 2026-12-17's day pass, six runs: 50067669999, 50072779215, 50074218391, 50092845405, 50104301063, 50106540789; whole run = first job start to last job end, as in the table above; rounded to 0.1 min): whole run 4.2, 3.9, 5.2, 5.5, 5.5 and 4.2 min (median 4.7), against the table's push-to-dev median of 6.7. `Rust tests (native)` 2.9-5.2 min, `Rust tests (studio)` 3.2-5.2, e2e shards 2.2-4.1, Clippy 1.6-3.1. The critical path moves between studio and native from run to run.
- **Where native's time goes** (dev push of 2026-12-17, Rust cache fully restored): restoring the cache 19 s, `cargo test -p native --lib --bins --tests` compiling for 5 min 22 s, the 2,621 tests running in 48 s. About 4 min 48 s of the compile is `native` itself; the crates.io index update and the other workspace crates take the 34 s before it. Swatinem/rust-cache keeps dependencies only, so `native` compiles from scratch on every run.
- **Why it compiles slowly:** `native` builds at `opt-level = 3` in the dev and test profiles (`Cargo.toml`, since 2026-10-03, for the Overviews page in `npm run tauri dev`; CI's native test job overrides it to 0, #2103), and `cargo test --lib --bins --tests` compiles it twice, once as a library for the bins and once as its own test harness, plus 7 bins. Its source grew from about 110,800 lines (2026-11-29) to 125,700 (12-08) and 141,600 (12-17): 28 % in 18 days.
- **Five page-test jobs, dealt test by test** (2026-12-29): the suite had grown from 1,032 tests (2026-12-25) to 1,431, and from 2,541 to 5,488 seconds of tests, mostly the new look's. Playwright's three shards took 12.2, 7.1 and 6.5 min in one run, since the slow files are neighbours. The first run of the five took 4.2-6.6 min per job, set-up included, beside 7.6-10 min for the three of a run started with it; both had their machines at the same busy time. A run that touches everything now has 18 jobs side by side instead of 16; GitHub runs 20 at once for the whole account.
- On 2026-12-17 the e2e shards spent about 30 s on set-up (checkout, Node, `npm ci`, Chromium) and 3-3.5 min in Playwright (1.8-3.0 min per shard since #2103's third shard).

**CI runs and failures, 2026-12-03 to 12-17 (runs and PRs counted up to 07:00 UTC on 12-17, the cut-off of every figure below):** 821 runs (155 pushes to dev, 666 on PRs, while 155 PRs merged). 48 failed: 6 on dev pushes and 42 on PRs. The 42 are the PRs' own failing checks, a run counting under each job that failed: Source checks 19, e2e 11, Clippy 8, Frontend lint 6, Rust tests 6, Hooks 32-bit 4, Web analyzer and Python 2. All 6 failures on dev pushes were single e2e tests, a different one each time, that passed on their PRs (2 in `no-page-scrollbar.spec.js`, one each in `same-highlight.spec.js`, `app-boot.spec.js`, `layout-splits-more.spec.js`, `overviews.spec.js`): about 4 % of dev runs. `playwright.config.js` sets no retries, so a flaky test fails the run. 10 runs were re-run (attempt 2 or later). None of the six e2e flakes has an issue of its own (the open #1801 covers the boot wait only); #2053 (a Rust render-manager test) and #2083 (a web-analyzer download test) were the two other flaky tests filed in this period.

**PRs merged into dev, 2026-12-03 to 12-17 (155 by the cut-off above, the period since every PR carries a findings comment):**

- Open to merge: median 2.5 h, 75th percentile 6.3 h, 90th 16.9 h, longest 121 h.
- Findings comments per PR (one per review round): 1 for 89 PRs, 2 for 40, 3 for 13, 4 for 8, 5 for 4, 6 for 1. So 43 % needed a second round. One-round PRs merged in a median 1.6 h, PRs with two rounds or more in 5.3 h.
- PRs whose findings cite #1909 (a test step that waited on the in-front list): 25, median 7.8 h open, against 1.9 h for the rest. The four longest (59-121 h) each had 4 or 5 rounds and in-front steps.
- 48 PRs merged 11-27 to 12-02 have no findings comment: they predate the rule (housekeeping pass 3).

**Other costs, from the agents' notes:** a first review costs about 150-300k tokens and a changes-only review 120-250k (measured 2026-12-10); 5 PR agents with their reviews hit the 5-hour usage limit twice on 2026-12-08, and 3 agents plus 1 reviewer once on 12-09. Reviews found real bugs in nearly every agent-built PR (2026-10-24: 6 of 9; 2026-11-15: nearly all; those notes are kept outside the repo, so this line is the record), which is why every PR gets one.

## What the 2026-12-17 review checked

Recommendation: a timed spike on the native test build (below). Checked and kept:

- **Review before merge, one full review then only changes:** kept (since 2026-12-21 the review loop in docs/pr_rules.md, a separate reviewer re-checking each fix round, at most two). The rounds cost time, but each later round exists because the earlier one found something; the token cost was already cut by the changes-only rule (2026-12-10).
- **In-front test steps before merge:** kept. They add a median 5.9 h to the 16 % of PRs that have them; the rule exists because about 35 PRs had merged with their game checks open. The cost that remains is the older steps: 41 steps of PRs merged before the rule are still open on #1909, and those of PRs since the last stable release hold the stable channel until each is run or named in the release PR as shipped unchecked (`versioning_and_releases.md`).
- **`merge_train.py` against GitHub's merge queue:** kept. GitHub's merge queue is offered only to repositories owned by an organization, so using it would mean moving the repo (its Pages site, release URLs and the updater's feed with it). The train does the same update-test-merge loop, at one CI run (about 6.5 min) per merge.
- **Larger GitHub runners:** not tried. They are billed per minute, while the 4-core Windows runners are free for a public repo.
- **sccache or a shared compile cache:** not tried. It would only save `native`'s compile on runs that do not change `native` or the crates under it, and how many PRs those are was not measured.

## Spike: native's tests at a lower opt-level, three e2e shards (#2097, 2026-12-17)

Tried in PR #2099 by changing only `ci.yml`: the `native` part ran `cargo test -p native --config profile.test.package.native.opt-level=N`, and the e2e suite ran in 3 shards instead of 2. Bar: the whole run under 5 min, with no test more than 3x slower. **Result: the whole-run target is met at opt-level 0 but the per-test bar is not, so the setup stayed as it was until the owner decided** (decision below). Opt-level 1 misses both.

**CI, minutes (native compile and test run in seconds, from the job log's `Finished` line and its last `test result` line; "Whole" is the run's start to its last job's end, runner queue time included):**

| Run | Whole | Native job | Native compile | Native tests | e2e shards |
|---|---|---|---|---|---|
| Control: 5 dev pushes, 12-16/17 | 4.97-7.12 (median 6.13) | 4.72-6.85 | 210-322 (median 258) | 42-72 (median 49) | 3.68-5.03, 2 shards |
| opt-level 1, run 1 | 5.33 | 5.05 | 204 | 60 | 2.63 / 2.90 / 3.37 |
| opt-level 1, run 2 | 4.85 | 4.55 | 177 | 65 | 2.17 / 2.80 / 2.18 |
| opt-level 1, run 3 | 6.13 | 5.50 | 227 | 62 | 2.15 / 3.75 / 3.30 |
| opt-level 0, run 1 | 3.75 | 2.98 | 82 | 58 | 3.47 / 3.02 / 3.20 |
| opt-level 0, run 2 | 3.92 | 2.95 | 82 | 60 | 2.92 / 3.43 / 2.60 |
| opt-level 0, run 3 | 5.32 | 2.73 | 74 | 57 | 3.30 / 3.57 / 2.10 |

- Opt-level 0 run 3 went over 5 min only because the Rust test jobs waited 76-92 s for a runner (jobs created 08:18:01, started 08:19:17-08:19:33); its longest job took 3.6 min.
- `profile.test` covers every `native` unit `cargo test` builds, the library the bins and integration tests link included: `Compiling native` (from its log line to `Finished`) took 46-54 s at opt-level 0 (3 runs), 2 min 26 s-3 min 13 s at 1 (3 runs) and 3 min 3 s-4 min 48 s at 3 (the 5 control runs, median 3 min 49 s). Opt-level 1 still runs most of LLVM's passes, which is why it saves only about a quarter.
- At opt-level 0 the critical path moves to the e2e shards (2.1-3.6 min), then `Rust tests (native)` (2.7-3.0 min) and `Rust tests (studio)` (2.5-3.4 min), so a fourth shard would gain little until those are cut too.
- The test run itself goes from about 49 s to 57-60 s in CI (1.2x); no test timed out or failed.

**Per-test times** (libtest's `--report-time` JSON on native's lib harness, 2,621 tests, on a local Windows PC: opt-level 3 and 0 twice each, opt-level 1 once; CI prints only each test binary's total). Tests that took 0.1 s or more at opt-level 3 never differed by 3x between the two opt-level 3 runs, so at that floor a 3x change is real. "Over 3x slower" below means 0.1 s or more at opt-level 3 and over 3x slower than that run:

- Opt-level 1 (one run, set against each opt-level 3 run): 7 and 14 tests over 3x slower, 3.0-4.0x, the worst `patch::protocol47_files::tests::a_record_that_cannot_be_saved_stops_the_batch` (0.37-0.43 -> 1.46 s); none takes 1.5 s, and all are protocol-47 tests but one player-search test.
- Opt-level 0: 43 tests over 3x slower in both repeats (39 `patch` tests (37 of them protocol-47), 3 problem-report bundle tests, 1 player-search test), 3.0-9.3x. The largest growth is `problem_report::fuzz_tests::the_mask_never_panics_and_keeps_the_length`, 1.2-1.3 s -> 4.9-5.2 s (about 4x, +3.7 s); three more pass 2 s in at least one repeat (`a_batch_converts_each_demo_records_it_and_undo_puts_them_all_back` 0.6 -> 2.2 s, `a_demo_only_named_p47_with_no_converted_partner_is_offered` 0.3 -> 1.4-2.2 s, `a_record_that_cannot_be_saved_stops_the_batch` 0.4 -> 1.8-2.0 s), and 19 of the 43 take 1 s or more in at least one repeat. Outside the 43, `patch::protocol47_files::tests::undo_of_a_batch_marks_every_entry` goes 1.2-1.4 -> 3.5-3.7 s (2.7-3.0x), and the worst ratio of any test is `overview::image::tests::many_colours_come_down_to_the_palette`, 0.08-0.10 -> 1.8-2.8 s (22-29x), which sits just under the 0.1 s floor.
- The longest tests (the `hlcr::take_frames` stall tests, 4.3-5.5 s at opt-level 3) wait on timers: unchanged in one opt-level 0 repeat, 1.4-1.8x (7.8-8.0 s) in the other, so under load they are the ones most likely to flake.
- The sum of all test times went from 128-136 s to 186-221 s (opt-level 0) and 158 s (opt-level 1).
- On the CI runner (a throwaway run of `cargo test -p native --lib` at opt-level 0, 2,626 tests): the slowest test was the same fuzz test at 5.8 s (1.3 s locally at opt-level 3), `undo_of_a_batch_marks_every_entry` took 4.4 s, the two stall tests 4.2 and 5.2 s, and no test passed 10 s; the whole lib run's test times summed to 186 s.

**Decision** (owner, on #1936, 2026-12-17): switch to opt-level 0 with 3 e2e shards, accepting 43 tests that run 3-9x slower (the slowest 1.3 -> 5.2 s locally and 5.8 s on a runner, four over 2 s, none near a timeout), for runs of about 4 min instead of 6. The work is #2103.
