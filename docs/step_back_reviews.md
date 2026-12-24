# Step-back reviews

Housekeeping (`housekeeping.md`) keeps the project tidy. It never asks whether the way something is built is still the best way to build it. A step-back review does: it takes one area of the app, looks at how it works today and what that costs, checks what else exists now, and ends with one recommendation the owner decides on.

## When

**Cadence: on demand, suggested after a week.**

That line is where the cadence is decided; CLAUDE.md only repeats the suggestion below so a session knows to make it. On demand means a review runs when the owner asks for one; several in a month is fine. When the newest date in the log below is more than 7 days old, the main session may suggest one in a line (CLAUDE.md, Comments & Docs), and it runs only if the owner says yes. The owner chose this over a fixed cadence (weekly, every two weeks, monthly) on the standing question list.

A review takes about 1 to 2 hours: one research agent, and one decision for the owner at the end.

## Areas, in rotation

One area per review. The next review takes the area that has gone longest without a row in the log below (never reviewed first, in the order listed), unless the owner names another. A review whose recommendation lands in another area is still logged under the area it set out to review.

1. **Capture:** HLAE and the hook DLL (`goldsrc-hooks`). How footage is taken out of the game and customised for movies; which capture work the hook DLL could take over; recording formats.
2. **Rendering:** FFmpeg, output formats, NVENC and other encoders, render speed and quality.
3. **Capture → render → VEGAS:** the whole path from a highlight to a clip on the VEGAS timeline: hand steps, waits, file sizes, relinking.
4. **Highlight finding and analysis:** the demo parsers, the analyzer, highlight detection.
5. **Studio in everyday use:** the app's pages and flows as the owner uses them: clicks, waits, confusing screens.
6. **Dev workflow:** CI, agents, reviews, the merge process.

## What a review contains

1. **The current way:** what the area does today and how, with file and doc pointers. Short.
2. **Measured pain:** what it costs, from evidence, not impressions: activity logs, failed batches, workarounds in the docs and notes, open issues in the area, timings. Each claim names its source.
3. **Alternatives:** what else exists now (other tools, newer versions, a different split of work between our code and a third party's), each with evidence: release notes, docs, measurements others published, our own past R&D. Say what each would cost to try.
4. **One recommendation**, one of three:
   - **Keep:** checked, still the best way. Say what was checked, so the next review of this area starts from there.
   - **Timed R&D spike:** an `[R&D]` issue with a measured test and a time box, for an alternative that looks better but isn't proven.
   - **Switch:** only when an earlier spike or measurement already proved it. Research alone never switches anything.

The owner gets the recommendation as one question they can answer in a word, a line on the standing question list #1936; the log's Owner's decision cell stays `waiting` until it is answered there. On a yes, the review files the spike's issue. Anything else it turns up (bugs, small fixes, ideas) is listed in the report with a proposed issue each where docs/pr_rules.md, "Where an unrelated finding goes" gives it one, and a noticed-list line otherwise, and filed when the owner approves, the same report-first rule as housekeeping.

## Where it goes

The review itself is a report kept outside the repo, since it cites logs and local files: `step-back-<area>-<yyyy-mm>\report.md` in the test folder CLAUDE.md's `local/` rule points at (each person's `CLAUDE.local.md` names it). It runs on the machine that holds the activity logs.

What a review checked and each lasting fact about the area (a measurement, why an alternative was turned down, what a Keep rests on) goes into that area's doc in `docs/`, in the same PR as the log row, so the next review starts from the repo and never needs the report.

The row goes in a docs PR (`Release note: none`), with the date since it dates the review. The Owner's decision cell says `waiting` until the owner answers. When a spike ends, its finding goes into the area's doc and the cell gains the result (`Spike #NN: passed, switch filed as #MM` or `Spike #NN: failed, keep`). The commit that adds the row does not put the spike's issue in its subject as `(#NN)`: that would label the issue `on-dev` when the PR merges (`close_issues_on_dev.yml`).

## Log

| Date | Area | Recommendation | Owner's decision |
|---|---|---|---|
| 2026-12-06 | Capture | Timed R&D spike: DNxHR HQ render and direct NVENC capture against today's Ut Video + ProRes 422, to cut the render step | Spike #1816: measured; switches #1853 and #1854 accepted and built (PR #1914) |
| 2026-12-07 | Capture → render → VEGAS | Timed R&D spike (3 h, both installs): capture straight to HEVC NVENC through HLAE's pipe with a stream-copy finish, no render step, passing if it matches a HEVC render of a Ut Video capture within the noise between two Ut Video captures, keeps every frame and keeps up (`capture_to_vegas_path.md`) | Spike #1863: measured on both installs (PR #1887, `nvenc_direct_capture.md`); follow-up steps on #1863 open |
| 2026-12-17 | Studio in everyday use | Timed R&D spike (3 h, both installs): see a look change without a full capture and render, by watching one clip in the game with the batch's commands and no recording (the facelift's "Watch in game", on today's pages) and by a 1 s test capture with no render for what only a recording shows; passing if a watch in an open game starts within 20 s and matches the captured take's look, against today's 70 s capture plus 25 s render per try (`studio_everyday_use.md`) | Yes: spike #2096 |
| 2026-12-17 | Highlight finding and analysis | Timed R&D spike (4 h, no game): score #621's tags against the owner's Keep/Skip marks, passing if a "Worth a look" filter hides half the rows and keeps 90% of the Keeps (`highlight_finding.md`); the parsers and the one-life rule stay (every real demo measured parses in about a second) | Yes: spike #2095 |
| 2026-12-17 | Dev workflow | Timed R&D spike (2 h): build `native`'s test harness at opt-level 1, then 0, in CI (the library stays at 3) and add a third e2e shard, three runs each; passes if a CI run drops below 5 min (6.3-6.7 today, `Rust tests (native)` the critical path, 5 min 22 s of it compiling) with no test slower than 3x. Reviews, in-front steps and the merge train kept (`dev_workflow.md`) | Yes: spike #2097 (measured: PR #2099; switch question on #1936) |
| 2026-12-17 | Rendering | Timed R&D spike (2 h): run #1862, whether VEGAS shows the renders' colours right (FFmpeg converts with the BT.601 matrix and tags nothing); speed checked and kept: ProRes is CPU-bound, NVENC preset-bound on one shared encoder, a SATA drive caps every codec at about 3x (`rendering.md`) | Yes: spike #1862 |
