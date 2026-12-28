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
| 7. Export VEGAS EDL…, Add Scripts to VEGAS…, and after a move Find Moved Videos and Export VEGAS Relink List… | Render | 1-3 each |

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
| Pruning a big queue | Partly, and mostly by work already merged: + Find by Player adds only the demos a player is in (#2061), one copy of each recording (#1963), a tick box on each Group by heading (#2063) and Shift-click ticking a range of rows in the queue and in Highlight Details (#2064). Still open: demo tags (#1611), search by chosen fields (a facelift idea, not drawn). |
| Repeated messages | No. |
| Re-ticking a clip to capture it again | Not drawn. |

## What the 2026-12-17 review checked

- **Kept: the in-game review.** Within a demo an answer takes a median 9 s, and a demo switch adds the 12 s demo load, already cut from about 26 s by `ds_demo_fast_load` (#798, #1295). The 4.4-hour review was sent 2,317 highlights in 182 demos but answered 697 of them, in 54 demos, so even an instant load would have saved about 11 minutes of it (54 x 12 s); no cheap cut was found. Fewer highlights to review is area 4's question.
- **Spike recommended: seeing a look change without a full capture and render** (the facelift's "Watch in game", pulled forward onto today's pages, beside a short test capture for what only a recording shows). The owner's decision is in the log in `step_back_reviews.md`.
- **Not run:** a live click count in a test Studio; hand steps above come from `features.md` and the page code.

## Seeing a look change without a capture: the spike (#2096)

**Met the bar in 75 of 76 open-game watches; one HLTV watch on POST missed it at 22.8 s, cause not found.** A one-clip batch with its recording lines left out, started in a game that is already open, reached the clip's pre-roll in 2.5-19.1 s, and the look it showed matched the captured take; the same batch with a 1 s record window had its first frames on disk 16.4-17.2 s after the click, both matte streams written (bar 30 s). Today's try costs about 70 s of capture plus 25 s of render (above). The one miss: an HLTV watch on POST whose demo load ran slowly for its whole 20 s (22.8 s to the pre-roll; 1,485 load frames with a 99th-percentile frame of 40 ms, where an ordinary load of that demo at the same 8 ms budget takes about 900-1,000 frames at 10-17 ms). The PC showed no build, antivirus scan or system event in that minute; a vendor utility that uses one or two cores in bursts (Alienware Command Center) was running then and during the repeats, and was not ruled out. 20 more watches of that clip under the miss's own conditions (no `-addons`, 8 ms budget), 10 per install, reached the pre-roll in 11.8-12.9 s, except the first in each game: 18.3 s on POST and 19.1 s on PRE, where the first HLTV watches of the earlier games took 15.0-16.9 s; both slow first loads had one 7 s frame (3-5 s in the others) while the vendor utility was using one to two cores. So POV passes, and HLTV passes with one unexplained slow load in 52 runs of one HLTV demo; the first HLTV watch after a launch runs closest to the bar, and a first watch over 20 s is not excluded.

**How it was run** (2026-12-17, hook DLL from dev at 2683dd89, Brain account, 1280x720): batch files in the shape `runtime_batch.rs` writes (its golden `direct_to_video.txt`: init lines, a seek to 30 s before the pre-roll, the fast-forward, `sys_normal_speed` 5 s before the record start, `sys_sound`, a Scheduled Command, the record lines), started with `ds_capture_batch start` over the pipe as Studio sends it, the helper cfg's aliases sent over the pipe too. The files differ from Studio's in small ways (one `sys_normal_speed` line instead of three, `echo` markers of their own instead of the `[dod-studio]` ones, no take route alias), none of which runs before the pre-roll. Times are wall clock between `echo` markers in the game's console log: one just before the start line (the click) and one on the pre-roll's `sys_normal_speed` line. The game ran behind the other windows, except for the screen grabs below. The rows not marked `-addons` were launched without it, though Studio passes it (these installs have HD textures in `dod_addon`), and ran with the hook's defaults (`ds_demo_fast_load` at its 8 ms budget). The rows marked `-addons` and the screen grabs also picked up the settings saved by each install's in-game DoD Studio window (`dod_addon\dodstudio_ui\settings.cfg`, read by the hook at launch, not changed): on POST they set a 33 ms load budget, on PRE the 8 ms one, and on both they turn on Match POV and hide the screen shake, the head-hit red screen and teammate info, among others. HD textures were on in every run (the hook's default in an install that has them); `-addons` adds the HD detail textures. So the look match below was measured with the hook's defaults, HD textures included, and the screen grabs and the `mirv_fov` baseline show the saved look (the baseline pair shares it). Demos, read in place: `solifotw-gaul1` (POV, 98 MB, dod_solitude2), a clip from 6:49.64 to 7:13.62 on the demo bar around three kills; `ktps9qf-dice_clinic_m1_armory_h1_hltv` (HLTV, 85 MB, dod_armory_b6), a kill at 28:06.28; `solifotw-bewton` (POV, 209 MB, two maps, another recorder), a kill at 20:30.25; and `test-fixtures/ci_fixture.dem` (POV, 11 MB, dod_anzio, bots), a kill at 8:40.19. A demo larger than 209 MB was not timed. The Initial Commands under test were `mirv_fov 100`, `cl_righthand 0`, `hud_deathnotice_time 12`, `mirv_movie_splitstreams 3`, `mirv_matte_entities add 10`, `mirv_matte_xray 1` and `mirv_matte_worldmodels 1`, with `hud_deathnotice_time 555` as a Scheduled Command before the clip. Not run through Studio itself: Studio's side (`batch_reuse`, the markers its capture engine waits on, Last Batch) was not exercised, and its cold start adds a 5 s settle (`game_handoff::SETTLE`).

| Click to pre-roll, or to first frame on disk (s) | PRE | POST | Bar |
|---|---|---|---|
| Watch, open game, POV 98 MB (3 runs; first from the menu, then after another clip) | 16.1, 11.8, 12.6 | 16.1, 11.9, 11.7 | 20 |
| Watch, open game, HLTV 85 MB (3 runs, the first after launch) | 15.0, 12.5, 12.8 | 16.9, 22.8, 12.2 | 20 |
| Watch, open game, HLTV 85 MB, 8 ms budget as in the miss (10 runs in one game) | 19.1, then 12.6-12.9 | 18.3, then 11.8-12.0 | 20 |
| Watch, open game, HLTV 85 MB, `-addons` (10 runs in one game; POST at a 33 ms budget) | 15.8, then 13.2-13.4 | 15.2, then 10.7-10.9 | 20 |
| Watch, open game, POV 209 MB, `-addons` (3 runs) | 15.5, 14.9, 15.0 | 13.2, 12.6, 12.8 | 20 |
| Watch, open game, `ci_fixture.dem` 11 MB, `-addons` (3 runs) | 4.4, 2.7, 2.8 | 3.6, 2.5, 2.6 | 20 |
| Watch, cold start: launch to pre-roll (3 runs) | 18.6, 19.7, 18.4 | 19.4, 19.1, 19.2 | |
| Test capture, open game: first frame on disk (3 runs) | 17.2, 17.0, 16.5 | 16.7, 16.4, 16.6 | 30 |
| Test capture, cold start: launch to first frame on disk | 23.0 | 24.0 | |
| Whole 24 s clip captured, open game, 60 fps BMP | 33.1 | 33.6 | |

Most of each watch is the demo load (`viewdemo` with `ds_demo_fast_load`): 8-17.5 s for the 85-209 MB demos (the most for the first load after a launch), 1.6-3.4 s for the fixture. Then the jump and the 30 s fast-forward to the pre-roll: about 1 s for the 98 MB POV demo (a 230 s seek) and the fixture (176 s), 2.2-2.4 s for the 209 MB POV demo (825 s), 1.7-2.7 s for the HLTV demo (980-992 s). The pre-roll itself plays 5 s at normal speed before the record start would be. The batch reloads the demo even when that demo is already playing: that load is the one cut left. The first watch in each game runs 1.4-6.6 s slower than the rest. The PC's monitor was off from inactivity for the first set on PRE, and its state is not known for the later ones, so every set was run again: the first two rows and the open-game test capture row hold the later runs, and the first sets gave the same shape (PRE POV watches 11.7-14.4 s, HLTV 12.3-13.7 s; POST POV 14.3-16.1 s, HLTV 14.2-15.6 s; test captures 16.4-20.5 s).

**Look match.** The watch run recorded single frames at the first kill, the middle and the last kill (20 ms of `mirv_recordmovie_start`), and the full capture's take was read at the same moments (frames counted from its record start at 60 fps). Matched means the same picture by eye in the stills, with a mean pixel difference far below what one changed line gives: frames from the watch and the take differ by 0.02-5.5 of 255 on both installs in the rerun set (up to 7.8 in the first set, from the same first-kill cause), while the same moment with and without `mirv_fov 100` differs by 17.6-26.0 (the PRE first-kill pair left out: one of its frames was not rendered). The largest same-settings differences are at the first kill, where the shot is fired: the whole view sits a fraction of a pixel apart, a thin outline on every edge of the frame (12.5% of pixels on POST, 3.7% on PRE differ by more than 10), likely the shot's view kick caught at a slightly different instant, and the blood puff, the victim's fall and the shell casings land differently (difference stills kept out of the repo, `local\review-images\2096\`). To see what the screen shows, the game was brought to the front without the stay-behind lines and its window grabbed at the first and last kill, once without `mirv_fov` and once with it, on both installs.

| Initial or Scheduled Command | On screen during a watch (window grab) | In a 1 s test capture |
|---|---|---|
| `mirv_fov 100` | shown: a wider view than without it, in the frames recorded at the same moment (mean difference 17.6-26.0) | shown, same as the watch's frames |
| `hud_deathnotice_time 12`, Scheduled `hud_deathnotice_time 555` (the kill feed holds) | shown: the kill feed holds its lines at the last kill | shown |
| `cl_righthand 0` | no visible change: the view model stays on the right | no visible change |
| `mirv_movie_splitstreams 3`, `mirv_matte_*` | not shown: the screen draws the world, the view model and the HUD together as usual | shown: `world` and `entity` folders, 59-60 frames each, the view model only in `entity` |

Five of the 16 single-frame streams recorded with the game in front had an unrendered or part-rendered first frame (four all or mostly black, one with a black band at the top); none of the 24 recorded behind the other windows did, and every test capture's first frame was whole. A test capture is read past its first frame to be safe.

**What it means for a build.** Studio already has the parts: the batch file (`runtime_batch`), running it in a game that is already open (`batch_reuse`, #725), and the take checks. A Watch in Game is a different batch, not a capture with lines removed: it leaves out the record lines, the take route alias, the done-path `end` line and the stay-behind and run-in-background lines, brings the game to the front, and leaves the demo playing at the clip's end. A Test Capture keeps a 1 s record window at the first kill and does not render. Neither needs a new game command. `batch_reuse` refuses OBS mode, so in that mode either would launch a game.

## As built: Watch in Game and Test Capture (#2113)

Both are buttons on each Highlight Details card ([`features.md`](features.md), Highlights). Times through Studio itself, from the click to the strip's last line (the pre-roll for a watch, the take checked on disk for a Test Capture), Studio passing `-addons`, the hook's defaults, 2026-12-17. Demos: `solifotw-gaul1` (POV, 98 MB), `solifotw-dyelife` (POV, 113 MB) and `ktps9qf-dice_clinic_m1_armory_h1_hltv` (HLTV, 85 MB, the spike's), read in the PRE install's `dod` folder by both installs. A CPU sampler ran beside the later runs; runs while another agent's build used the CPU are kept out of the table and named below it.

| Click to pre-roll, or to the take checked (s) | PRE, POV | PRE, HLTV | POST, POV | POST, HLTV | Bar |
|---|---|---|---|---|---|
| Watch, open game | gaul1: 14.8, 13.9, 12.3, 11.7, 12.2, 11.6 | 12.8, 13.8, 14.4, 13.4 | dyelife: 12.7, 13.1 | 10.4, 10.4, 10.6 | 20 |
| Watch, cold start | gaul1: 18.4 | 23.9 | dyelife: 27.3, 21.6 | 26.1 | |
| Test Capture, open game, game kept behind | gaul1: 28.4, 26.3, 29.0; dyelife: 31.7, 28.5 | 26.3, 26.4 | dyelife: 25.9, 26.4 | 24.0, 24.0 | 30 |
| Test Capture, open game, game in front | gaul1: 25.8, 25.8 | | | | 30 |
| Test Capture, cold start | gaul1: 37.4 | | dyelife: 33.8 | | |

- **Watch, open game: all 15 runs meet 20 s** (10.4-14.8 s), POV and HLTV, both installs.
- **Test Capture, open game: 13 of the 14 runs in the table meet 30 s** (24.0-29.0 s); one PRE `dyelife` run took 31.7 s. Two more PRE HLTV runs, taken while another agent's build kept up to 13 cores busy, took 55.1 and 38.6 s: their demo loads ran 35.2 and 20.8 s against 10.8-11.1 s idle.
- **A cold start misses the watch's 20 s in 4 of 5 runs** (18.4-27.3 s; #2113 sets no bar for it): the first demo load after a launch is the slow one (14-25 s against about 11 s). A cold Test Capture took 33.8-37.4 s. Under a build's load the same cold runs took 28.5 and 43.8 s (watch) and 52.7 s (Test Capture), and one cold PRE `dyelife` Test Capture from before the sampler ran took 87.6 s (its clip is 1,102 s into the demo).

Where a Test Capture's ~26 s in an open game goes, read from the activity and hook logs: about 5 s of `game_handoff::SETTLE` before the capture engine sends to a game it reuses (the spike sent at once; older than #2113, #2121 is the issue), the demo load (about 11 s), the seek, fast-forward and 5 s pre-roll (about 8 s), 1 s of recording, and about 1 s for the batch's end and the take check (the spike stopped its clock at the first frame on disk). A watch skips the settle: it sends 0.3-1.4 s after the click. Keeping the game behind the other windows showed no difference beyond the run-to-run spread (2 runs in front against 3 behind, on POV).
