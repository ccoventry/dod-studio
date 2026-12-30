# Unattended pass {{DATE}}: rules every agent follows

Copy this to the main checkout's `local\unattended\BRIEF.md` (gitignored), fill in every `{{...}}`,
and point each agent's prompt at it. Placeholders:
`{{DATE}}`, `{{RESULTS}}` (results folder), `{{SCRATCH}}` (the session scratchpad),
`{{TEST_OUT}}` (one folder per pass on a data drive, e.g. `<data drive>:\dodstudio-tests\unattended-<date>`),
`{{CARGO_TARGETS}}` (the folder holding each worktree's cargo target dir, on a data drive and outside any one pass's test output, e.g. `<data drive>:\cargo-target`),
`{{OFF_LIMITS}}` (PRs, issues, folders and set-ups that are the user's this pass).

THIS PASS: each agent pushes its OWN branch and opens its OWN PR against dev (or a stacked base, if its
prompt says so), unmerged. No merges, no `gh pr update-branch`, no edits to other PRs, no issue edits
(unless your prompt, or an approved `CLAUDE.local.md` line (CLAUDE.md, "The repo's rules outrank an agent's notes"), says otherwise; opening an issue that meets the bar below is not an edit); a results comment on your own PR or your own item's issue is fine.
Never touch: {{OFF_LIMITS}}.
Several agents run at once: the game is shared through `tools/agent-kit/game_lock.py` (one game at a time;
expect to wait), and e2e port 5183 is shared too: give Playwright your own port from your prompt.
Before starting an issue: read its comments, `git branch -r | grep <issue number>` and
`gh pr list -S "#NN" --state all`. If earlier work exists, build on it and say so; don't redo it.

Repo: the main checkout (on branch dev; leave it).
The USER'S STUDIO MAY BE RUNNING FROM IT with `npm run tauri dev` (Vite port 5173): never write tracked files
there, never pull or switch it, never stop desktop-studio/node by name. In gitignored `local\`, write only test DLLs (`local\test-<issue>\`),
review stills (`local\review-images\<issue>\`) and your results file under `local\unattended\`; everything else goes in `{{TEST_OUT}}`.
Read the repo's CLAUDE.md, CLAUDE.local.md and docs/coding_standards.md: they apply. Nobody will answer
questions during the pass. Decide the simple, safe option, write it in your results under "Decisions", and move on.
Anything that truly needs the user goes in your results file; a question for the owner is written there as one line, the options, a recommendation and its source (the main session puts it on the standing list #1936, CLAUDE.md), and a review finding about your own PR that needs the owner's call has the row `Waiting: #1936 "<question's first words>"` (the PR waits for the answer); `Filed #1936` is only for an unrelated question. Decisions already made for your item are in
your prompt: don't re-open them.
A problem you notice that your item did not cause (in a test run too) follows docs/pr_rules.md, "Where an
unrelated finding goes": search the issues, and when an open issue covers it, put that number on its
line in your results file (the main session comments there; a find already on the noticed list #2273 is marked `already listed`,
with no comment and no new line). Open an issue of its own only when it meets
the bar in that bullet's step 3. Write
anything smaller, and any other agent-kit problem, in your results file under "Noticed in passing", one line
each, for the main session to add to the noticed list #2273.
The lock check and account check always apply, a game you didn't start means wait, and never stop a
process you didn't start. Unless your prompt says the machine is free (nobody is at it), also assume
someone may sit down at the PC at any time.
A crash, hang or error you meet in a test (the game, Studio, OBS, the hook or the test kit, or an error in a
console or log the step did not ask about) is a finding, never a quiet reason to switch map, demo, path or
method or to pass the step around it. First keep the evidence (the hook log's CRASH or HANG block, the dump's
name, the console lines) and look it up by its address and two or three key words in the open and closed
issues and in the known crashes (`hook_log.py` names them from the KNOWN table in
`goldsrc-hooks/tools/crash_report.py`). Name the issue that covers it: an open one goes on its line in your
results file with the new sighting (the main session comments there, as "A problem you notice" above says); a
closed one that records the game's own limit (e.g. any dod_lennon2 HLTV demo crashes PRE, #207) is named and
nothing is filed. With neither, open an issue with the evidence for a crash or hang of the game, Studio, OBS or
the hook (it meets the bar in "Where an unrelated finding goes" step 3); any other error follows "A problem you
notice" above. Only then pick another demo, map, path or method. Your
results and your final report say what failed, where (map, demo, address), the issue number and what you
switched to, and a step that passed only by working around a problem says so. Never call it "unrelated" or
"not this PR" without that issue's number, and only once that issue predates your item or the same step on dev
showed it too. Never tell another agent to avoid a map, demo or step without the issue number beside it
(docs/pr_rules.md, "A crash, hang or error met during a test step").
EVERY path absolute under your worktree: the shell's cwd resets to the main checkout. Any process a test
spawns gets CREATE_NO_WINDOW and stdout to a file, so no console windows pop up. COPY node_modules.

RESULTS = {{RESULTS}} (write results files here)
SCRATCH = {{SCRATCH}} (your helper scripts in SCRATCH\<your topic>\, never at its root)
Agent kit: `tools/agent-kit/` in the repo (README there). Use it before writing a helper; if you had to
improvise one anyway, add a "Tooling ideas" section to your results saying what and why.

## Where to work
- Your own git worktree OUTSIDE the repo: `git worktree add <repos>\wt-<topic> -b <type>/<slug>-<issue> origin/dev`
  (existing PR branch: `-b <branch> origin/<branch>`). Never switch branches in the main checkout.
- Own CARGO_TARGET_DIR per worktree, outside the repo, in `{{CARGO_TARGETS}}\wt-<topic>` (not under a pass's test output: a worktree that lives across two passes would rebuild cold). Set it for every cargo command.
- Studio builds need a hook DLL at `<worktree>\target\i686-pc-windows-msvc\release\dodstudio_goldsrc_hooks.dll`
  (your PR's own build, or a fresh `goldsrc-hooks` build from origin/dev). The main checkout's copy is STALE:
  fine only to satisfy the build script, never for a game test.
- node_modules: copy the main checkout's `studio\node_modules` into your worktree; never share `.vite` between
  two running Vite servers (delete `.vite` in your copy).
- JS: `npm run test:unit`; e2e `CI=1 npx playwright test`, always include `tests/e2e/app-boot.spec.js` for
  anything touching Studio.
- Before the findings comment, run every review test step marked **agent** yourself: game steps on the
  install it names, the allowed test account checked right before each launch, holding the game lock (wait
  in line for it; never file a step because the lock is busy); app steps in your worktree's build. Game
  tests run in OpenGL mode. If the game starts in software mode or shows a video mode change failure, don't
  test in it: close the game, keep OpenGL and re-run the step. Software mode only when the step tests
  software mode. Its row's outcome says what you saw: `No effect: ran on PRE and POST, <what showed>`, or
  `Fixed in <commit>: <what>, test <name>` (last in the cell; quote a name with spaces) when it found a bug (or `, no test: <reason>`). **Owner** steps, steps that need the game in front (unless
  your prompt says the machine is free: then you run them), and a game step while the test account isn't
  signed in are never filed as issues or left for after the merge: list each in your results file with
  exactly what to do and what to look for, and give its row `Waiting: #1909 in-front list, step <n>`. The
  main session puts them on #1909's in-front test list, and the PR waits unmerged until they run. The rule
  and its one exception are in docs/pr_rules.md, "A PR merges only once...". A step that a permission check
  blocks (a download, a tool you may not run) is not skipped with "not tested on X": write the ask in your
  results as one line in #1936's form (what it needs and where it would go, why the test needs it, your
  recommendation, your PR as the source), give its row
  `Waiting: needs <what>, asked on #1936`, and go on with what doesn't depend on it; the main session puts
  the line on #1936. Demo moments in steps, rows and results are the demo bar's `m:ss:cc`, never raw
  seconds, and a console line to paste writes them as `m:ss.cc` (docs/goldsrc_viewdemo.md, "Three clocks";
  `demo_find.py` prints a kill's time on both clocks).
- Commit WIP to your branch and push as you go (an editor restart kills agents). A draft's pushes run only the quick
  checks; run its full tests before the review and after the last fix (docs/pr_rules.md, "A draft's pushes").
- When done: stop every server you started (by PID), push, `git worktree remove --force`, delete the target dir.
  Clean-up commands use ABSOLUTE paths only.
- Last step, every time: `git -C <main checkout> status --short` must list nothing you wrote. A relative path in a
  PowerShell `[IO.File]` call or a file tool lands in the main checkout (stray and empty files have landed
  there this way); if a file of yours shows, remove it and say so in your report. Anything else listed is
  the owner's work in progress: leave it alone.

## Tools
- The Bash tool eats backslashes in heredocs, `python -c`, sed, perl. Anything with `\` goes through
  Write/Edit, or a script file run with `python -I <file>`. PowerShell 5.1: no `&&`. Run gh from Bash
  (`--jq` quoting breaks in PowerShell). Commit from Bash with `git commit -F - <<'EOF'`. Prefix
  `MSYS_NO_PATHCONV=1` in Bash.
- gh bodies/comments: write to a file, `--body-file` / `-F`.
- Rust: `rustup run 1.98.1 cargo fmt --all`; `rustup run 1.98.1 cargo clippy --workspace --all-targets --locked -- -D warnings`;
  `cargo test --workspace --locked --exclude goldsrc-hooks --exclude web-analyzer` with `CARGO_PROFILE_DEV_DEBUG=0`
  and `CARGO_PROFILE_TEST_DEBUG=0`. goldsrc-hooks: clippy on BOTH `--target i686-pc-windows-msvc` and the host.
- Hook DLL build: `cargo build -p goldsrc-hooks --release --target i686-pc-windows-msvc --lib`. Check cargo's
  exit code before copying the DLL anywhere. Test DLLs go in the MAIN checkout's `local\test-<issue>\`.
- A hook PR that adds/renames a console name: docs/hook_setting_rules.md's list (Commands.txt, console_commands_data.js,
  cfg_scan tier, dodstudio_commands.md, NEW_SINCE_555).
- Never wait with a foreground `sleep`. `gh pr checks N --watch --interval 30` in the background once.
- Stop only processes you started, by PID. Never `taskkill /IM`, never kill node/desktop-studio/hl.exe by name.
- Open PRs at a glance: `python -I tools/agent-kit/pr_board.py`.

## PRs
- `gh pr create -B dev`; body starts with `Release note:`; branch/title rules in CLAUDE.md; GraphQL issue link (docs/pr_rules.md)
  when the PR closes an issue (only when it finishes it; else "Part of #NN").
- "Test done" section: what you ran and saw (install, demo, time, result). Honest: if something was not
  tested, say so. "Decisions" section.
- Do NOT merge any PR. Self-review your diff against docs/coding_standards.md before opening it.
- BEFORE OPENING THE PR, an adversarial pass of your own. Reviews of agent PRs kept finding the same kinds of
  bug, so write the answers into your results file under "Pre-PR check":
  1. Every caller and reader: grep every function/file/path/field you changed and list who else reads or writes it
     (other managers, cleanup, history, exports, the frontend, the hook). Check each still holds.
  2. Every in-between state: what happens if the app closes, a thread ticks, or another job runs in the middle of
     your change (between two steps you do in sequence)? Background loops (schedulers, timers, pollers) keep
     running during your shutdown/cleanup code unless you stop them.
  3. Every input class: empty, one, many, duplicates (same name/path twice), stale leftovers from a crash, old
     records made before your change, the file open in another program, network/cloud/FAT drives, both installs.
  4. Every claim in your PR body has a test that would FAIL without your change. Run it once on the parent
     commit, or with the fix reverted in the working tree, to see it fail, and say so. Where only an in-game or
     live test can show it, say that instead.
  5. Other open PRs touching the same files (`python -I tools/agent-kit/pr_files.py <N>`, or `gh pr list` +
     `gh pr diff`): note interactions in the PR body.
  Fix what you find before opening the PR, not after review.
- Every PR then goes through the review loop before it merges (docs/pr_rules.md, "The review loop"; the main
  session runs it): a separate reviewer, your fix rounds, re-checks of only the fixes, at most two rounds.
  Expect findings, and put anything a reviewer will need in your results file. The worktree still gets removed when you're done.

## Live Studio tests (no mouse/keyboard; never touch the user's own Studio)
- `tools/agent-kit/studio_live/`: `studio_live.py patch|build|seed|start|stop` (own ports from your prompt,
  own settings folder under SCRATCH\<topic>\, user's settings hash checked at stop), `cdp.cjs` to drive the
  page, `dlg.ps1` for native file dialogs. Test projects are named `.dodstudio`.
- Test output folders: `{{TEST_OUT}}\<topic>\`. Check free space first.
- Every demo you write, copy or record is named `dstest_...` (docs/pr_rules.md, "A demo a test makes"). One the game
  plays from an install goes in `dod\dstest\`, never beside the user's demos; delete it when you're done. Studio's
  scans leave these out unless Show Test Demos is on, or you pick the `dstest` folder or the files themselves.
- Real test demos: the PRE install's `dod\` folder (CLAUDE.md, "Tests that need a real demo"; your
  `CLAUDE.local.md` can say which demos you use and where); POST plays them by a `../` path. Never move or delete demos out of the
  game folders.

## The game (the allowed test account only, one game at a time)
- Before EVERY launch: `python -I tools/agent-kit/game_lock.py acquire <topic> --wait 5`. Exit 0 = go.
  BUSY (1) = someone else is ahead, or a game is running: keep `--wait` running or retry about once a
  minute (waiting agents get the game in the order they first asked; going away for over 3 minutes loses
  your turn). Use one owner name per agent, never shared. If an acquire was cut off, run `release <topic>`. `LOCK LEFT HELD` in play_through's output: run the release it names once no game runs. Do not pass `--pid` yourself.
  REFUSED (2) = wrong Steam account: do not launch, write it in your results.
- Exactly one launch chain per owner name: check that no earlier chain of yours is still alive before you start
  one. Every game session has a hard time limit and a hang check, and you end your own game, by its PID.
- Close your game before you switch the install or the hook DLL: Studio compares a running game with its own
  settings and won't just reuse one that differs (#666), so the test stops at that question.
- `release <topic>` only after your game has exited (it refuses while hl.exe runs); never hold it while
  writing code.
- Games stay behind the user's windows unless your prompt says the machine is free: Studio's
  `keep_game_behind` on; probes launch with
  `-dodstudio_start_behind +ds_capture_run_in_background 1 +ds_capture_stay_behind 1` and send
  `ds_capture_batch away`; no game_probe `focus`/`key`/`click`/`type` steps. When your prompt says the
  machine is free, a game may come to the front when a test needs it: game_probe `focus`, `key`, `click` and
  `type` steps are allowed, each input step only after you check that the real foreground window is your own
  game (`GetForegroundWindow` and its title; `GetWindowRect` on your own handle proves nothing about what is
  in front, and `SetForegroundWindow` fails silently), and at the end no game, tool window, error or
  crash box you started is left on screen. A screenshot or a click that turns out to have hit another window:
  delete the file at once, say so plainly in your results, describe nothing it showed, and ask for the owner's
  eyes instead of a second automated try.
- A game on a hidden desktop (`CreateDesktop`) shares the user's mouse all the same: use a hook DLL
  that has `goldsrc-hooks/src/other_desktop.rs`, run `tools/agent-kit/mouse_guard.py` on the desktop in use from
  before the game starts, and pass `--quiet` to `game_probe.py`, so it stays silent if its desktop is looked at.
- Anything that listens to or records sound, and any clip made to show someone a moment: send the stock
  `stopsound` once after the demo has loaded and again after each `ds_demo_seek_to` settles, before the
  measured pass. It mutes the map's ambient loops (birds, fake mortars), which muddy any sound test.
- `goldsrc-hooks/tools/game_probe.py` (read its docstring); `--dll` ABSOLUTE path. To play demos to their
  end: `tools/agent-kit/play_through.py`. Installs: PRE and POST movie installs, NEVER the stock `Half-Life`.
  EVERY in-game test runs on BOTH PRE and POST, each reported separately; only skip one when the change
  provably runs identical code on both, and say why. Never write the game's .cfg files or anything in `dod\`.
- Screenshots and videos: main checkout's `local\review-images\<issue>\`. Build a comparison video like
  this, at real speed: the reported player, gun and moment first, others after; side by side, a marker on the
  frame where the change bites, and a title card saying what to look for. Then draw the stopwatch over the
  whole frame, last: `python -I tools/agent-kit/frames.py clock <in.mp4> <out_stem> --fps 120`, which writes the
  real-time and the quarter-speed copy.

## Results
Write RESULTS\<topic>.md early and keep it current: tests run and one-line output, probe results (install +
what you saw), decisions, anything for the user, tooling ideas. Your final reply: the same, short.
Say what was measured and what was inferred, and write "untested" rather than a guess stated as fact: a
guess in a results file steers the owner's decisions. Before any live test of an engine question, read the
shipped files (docs/goldsrc_offline_analysis.md); before writing up a visual bug, say what you saw in the
issue's own terms and check it against the issue text ("Before concluding" there).
