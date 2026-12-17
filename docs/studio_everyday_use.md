# Studio in everyday use: where the time goes

How the owner's everyday flow through DoD Studio runs today (scan, review, capture, render, VEGAS), what each step costs as measured from activity logs, which of those costs the planned UI facelift covers, and what the step-back review of this area checked (`step_back_reviews.md`, 2026-12-17), so the next review starts from here. The capture-to-VEGAS file path itself is [capture_to_vegas_path.md](capture_to_vegas_path.md); the pages are described in [features.md](features.md).

## The flow today

| Step | Where | Hand steps |
|---|---|---|
| 1. Add demos: + Add Folder, + Add Demo Files, a drop, or + Find by Player (#2061) | Highlights | 1-2 per folder |
| 2. Review highlights in the game: Y, M, N per highlight, E for the kill range and a note | in-game Review (#623) | 1 key per highlight |
| 3. Tick the Keep rows, Start Capture Batch | Highlights | 2+ |
| 4. Render: Render While Capturing, or the Render tab after the batch | Render | 0-2 |
| 5. Look at a clip: Render tab, Open Output, the file in Explorer | Render, Explorer | 3 |
| 6. Change the look: Configuration → Commands (Initial or Scheduled Commands), or a cfg the Initial Commands `exec` | Configuration | 2+, then back to step 3 |
| 7. Export VEGAS EDL…, Add Scripts to VEGAS, and after a move Find Moved Videos and Export VEGAS Relink List… | Render | 1-3 each |

A capture batch unticks each highlight it captured, so capturing the same clip again (step 6 back to 3) ticks it again by hand.

## What it costs (measured)

From the owner's activity logs, 2026-11-09 to 2026-12-15 (30 days with a log, 341 Studio starts; some starts are test builds, so counts are upper bounds where a test could add to them), and the hook DLL's logs for load times.

**Reviewing is where the hours go.** 43 reviews ended in that time, holding 2,051 answers over 17.2 hours of review; the longest ran 4.4 hours (697 answers). The 2,211 answers read back to Studio in all come from 49 reviews, 6 of which have no logged end; of those 2,211, 1,896 were No (86%), 222 Yes (10%) and 93 Maybe (4%); 230 kill ranges or notes were typed with E. The next answer in the same demo came a median 9 s after the last (2,022 gaps); after a move to the next demo, a median 24 s (162 gaps). That 15 s is the demo load: the hook's `fast_load:` lines give a median 12.8 s over 2,144 loads, close to the 12.4-13.9 s `goldsrc_viewdemo.md` (#1295) measured for the 8 ms budget. 18 of the 43 reviews ended with no answer, several restarted within minutes of each other on the same 2,355 highlights.

**Changing the look costs a capture and a render each time.** 19 of the 27 capture batches held one clip, and 18 of those came in 7 runs of 2 to 4 batches of the same clip minutes apart: a look being tuned. The longest took 2 hours on one clip (6 batches, 2 previews), the Initial Commands going from 4 lines to 5, 7 and 6 between them, the changes being HLAE's matte streams (`mirv_movie_splitstreams`, `mirv_matte_*`), which only show in a recording. One such batch took a median 70 s from Start Capture Batch to its end (game start about 10 s, demo load about 19 s, then about 40 s to reach and record a 10 s clip at 300 fps, 2560x1440), and its render 25 s (ProRes through `prores_aw`; 2 to 2.5 min before #1854). Each try also leaves another file (`..._row12_3.mov` to `_6_1.mov` for that clip).

**Pruning a big queue is one search at a time.** After adding about ten folders at once (scans of 347, 781 and 1,291 demos (9 unreadable), the last taking 5 min 43 s; 883 identical copies skipped in one scan; the 50,000-entry walk limit hit 4 times), the owner cleared demos by typing a search and pressing Clear 20 times in 4 minutes, taking the queue from 787 to 449 demos.

**Some messages repeat.** One overnight batch with Render While Capturing showed 330 "1 highlight(s) marked Rendered." toasts, one per take. The same 7 unreadable demos were named in a warning on each of 8 scans of their folder in 4 minutes. "Status set to None." came 12 times in 3 minutes as statuses were set one row at a time. Find Moved Videos ran 9 times in 3 minutes, each saying the same 71 videos were still missing.

## What the UI facelift covers

The facelift (on hold; plan `docs/ui_facelift/build-plan.md` on branch `claude/project-thread-u4stt5`, whose step numbers below are that draft's as of 2026-12-17, PRs #1361, #1364, #1390) is the planned answer to how the pages look and where settings live. Against the costs above:

| Cost | Covered by the facelift? |
|---|---|
| Tuning a look by capture and render | Partly. Its step 12 has "Watch in game on any row" (a one-clip batch with the record lines left out), but behind steps 4, 8, 10 and 11, and a watch can't show what only a recording makes (split streams, mattes). The config-first model changes where the look is set, not how fast it can be seen. |
| Review time | No. Step 18 changes what Keep does, not how fast a review runs. The lever is fewer highlights answered No, which is highlight finding (area 4). |
| Pruning a big queue | Partly, and mostly by work already merged: + Find by Player adds only the demos a player is in (#2061), one copy of each recording (#1963). Still open: select all per group heading (#2063), shift-click ranges (#2064), demo tags (#1611), search by chosen fields (a facelift idea, not drawn). |
| Repeated messages | No. |
| Re-ticking a clip to capture it again | Not drawn. |

## What the 2026-12-17 review checked

- **Kept: the in-game review.** Within a demo an answer takes a median 9 s, and a demo switch adds the 12 s demo load, already cut from about 26 s by `ds_demo_fast_load` (#798, #1295). The 4.4-hour review was sent 2,317 highlights in 182 demos but answered 697 of them, in 54 demos, so even an instant load would have saved about 11 minutes of it (54 x 12 s); no cheap cut was found. Fewer highlights to review is area 4's question.
- **Spike recommended: seeing a look change without a full capture and render** (the facelift's "Watch in game", pulled forward onto today's pages, beside a short test capture for what only a recording shows). The owner's decision is in the log in `step_back_reviews.md`.
- **Not run:** a live click count in a test Studio; hand steps above come from `features.md` and the page code.
