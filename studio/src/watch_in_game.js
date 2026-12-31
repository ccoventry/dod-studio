// watch_in_game.js
// Watch in Game and Test Capture (#2113): the two Try buttons on each
// Highlight Details card (detail_pane.js sends `TRY_EVENT`), which show a look
// change without a capture and a render.
//
// - Watch in Game plays the highlight in the game, in front with its sound,
//   from its pre-roll, as its capture would look (`watch_in_game` in the
//   backend). Its steps, from the click to the clip's pre-roll, show on the
//   strip under the Highlight Details header (`watch_progress` events).
// - Test Capture is a normal capture batch of the highlight cut to 1 s at its
//   first kill, in a `test_capture_` session of its own; its takes come back
//   as `test_capture_takes_verified`, never as a real batch's, and its folder
//   opens when it lands. The capture footer shows its progress.
//
// Both use the Capture tab's settings as Start Capture Batch would
// (`batchSettingsPayload`). The decisions live in watch_in_game_logic.js.

import { listen } from '@tauri-apps/api/event';
import {
  watchInGame, startCaptureBatch, checkEngineProcesses, runningGameForBatch, revealInExplorer, logFrontendEvent,
} from './ipc_bridge.js';
import { batchSettingsPayload, isCaptureRunning, isCaptureStarting, getCommandsState } from './capture_pane.js';
import { isBatchStillRunningInGame } from './batch_catch_up.js';
import { ensureSteamReady } from './steam_guard.js';
import { hookDllRefusal, watchHookDllRefusal } from './hook_dll_check.js';
import { setTestCaptureBatch } from './obs_test_flag.js';
import { confirmMissingWads } from './missing_wads.js';
import { confirmOpenGameMapBuilds } from './map_build_confirm.js';
import { showToast } from './toast.js';
import { isDamagedWithNoMap } from './no_map_demos.js';
import { placesNow } from './place_names.js';
import { STRINGS } from './strings.js';
import {
  TRY_BUSY_EVENT, TRY_EVENT, watchPayload, testCapturePayload, watchStep, landedTestTake, isTryBusy, setTryBusy, setTryHintSource,
} from './watch_in_game_logic.js';

/** How long the strip keeps a watch's last line. */
const END_LINE_MS = 8000;
/** How long after a Test Capture's last status line its takes may still arrive. */
const TAKES_GRACE_MS = 5000;

/** How long a watch may wait for its last event before its buttons come
 *  back anyway: past the backend's own follow (240 s). */
const WATCH_GIVE_UP_MS = 250000;

function setBusy(value) {
  setTryBusy(value);
  document.querySelectorAll('.streak-try-btn').forEach((b) => { b.disabled = value; });
  document.dispatchEvent(new Event(TRY_BUSY_EVENT));
}

/**
 * Wires the rows' Try buttons. `getState()` gives `{ targetDrives }` for the
 * capture settings, as Start Capture Batch reads them.
 * `offerLocalCopies(path)` is local_copies.js's offerFor: it asks about a demo
 * on Google Drive (#1993) and resolves whether to go on.
 */
export function createWatchInGame({ getState, offerLocalCopies = async () => true }) {
  const strip = document.getElementById('watch-progress');
  const lineEl = document.getElementById('watch-progress-text');
  const bar = document.getElementById('watch-progress-bar');
  const barFill = bar?.querySelector('.progress-bar-fill');
  let hideTimer = null;
  // The rows' hints read the Capture tab's commands and mode as drawn.
  setTryHintSource(() => {
    const commands = getCommandsState();
    return {
      initCommands: commands.init_commands,
      customCommands: commands.custom_commands,
      captureMode: document.querySelector('#config-capture-mode')?.value || '',
    };
  });

  // Each step names itself; `done`/`total` fill the bar by steps.
  const showLine = (text, done = null, total = null) => {
    if (!strip) return;
    clearTimeout(hideTimer);
    strip.hidden = false;
    if (lineEl) lineEl.textContent = placesNow(text);
    if (bar) {
      const measured = Number.isFinite(done) && Number.isFinite(total) && total > 0;
      bar.hidden = false;
      bar.classList.toggle('indeterminate', !measured);
      if (barFill) barFill.style.width = measured ? `${Math.min(100, (done / total) * 100)}%` : '';
    }
  };
  const hideLine = () => { if (strip) strip.hidden = true; };
  const endLine = (text) => {
    showLine(text);
    if (bar) bar.hidden = true;
    hideTimer = setTimeout(hideLine, END_LINE_MS);
  };

  // Why neither can start now, or null.
  const refusal = () => {
    if (isCaptureRunning() || isCaptureStarting()) return STRINGS.WATCH_IN_GAME.CAPTURE_RUNNING;
    if (isBatchStillRunningInGame()) return STRINGS.WATCH_IN_GAME.STILL_RUNNING_IN_GAME;
    return null;
  };

  // Whether `streak` of `demo` can be tried now; says why not. The buttons are busy from
  // here on, and free again when it can't. The question about a demo on Google
  // Drive can stay open for long, so what else runs is looked at again after
  // it. `streak.source_demo` is the copy's path once there is one.
  // `firstCheck`, when given, resolves the line that refuses the try (a
  // missing hook DLL, #2409's review), or null; it runs before the Drive
  // question and copy, which a refused try never needed.
  const canTry = async (demo, streak, firstCheck = null) => {
    const refused = () => {
      const why = refusal();
      if (why) showToast(why, 'warning');
      return why !== null;
    };
    if (isTryBusy()) { showToast(STRINGS.WATCH_IN_GAME.BUSY, 'warning'); return false; }
    if (refused()) return false;
    if (!(streak.kills || []).length) { showToast(STRINGS.WATCH_IN_GAME.TEST_NO_HIGHLIGHT_KILLS, 'warning'); return false; }
    // The game would try to load it for minutes before giving up (#2025).
    if (isDamagedWithNoMap(demo)) { showToast(STRINGS.NO_MAP_DEMOS.notPlayed(demo.name || demo.path), 'warning'); return false; }
    setBusy(true);
    showLine(STRINGS.WATCH_IN_GAME.CHECKING_DEMO);
    let goOn = false;
    let stop = null;
    try {
      stop = firstCheck ? await firstCheck() : null;
      goOn = !stop && (await offerLocalCopies(streak.source_demo)) && !refused();
    } finally {
      if (stop) {
        setBusy(false);
        endLine(stop);
        showToast(stop, 'error', 8000);
      } else if (!goOn) letGo();
    }
    return goOn;
  };

  // Nothing was started: the buttons come back and the strip goes.
  const letGo = () => {
    setBusy(false);
    hideLine();
  };

  const gameIsOpen = async () => {
    try {
      return await checkEngineProcesses();
    } catch {
      // Toasted by ipc_bridge.js; the backend looks again.
      return false;
    }
  };

  // Start Capture Batch's map checks for the one demo (#1547, #1592): a map
  // missing its WADs, or an open game holding another build of the map,
  // asks first. False when the player says no.
  const mapsReady = async (streak, gamePath, gameOpen) => {
    const paths = [streak.source_demo];
    if (gameOpen && !(await confirmOpenGameMapBuilds(paths, gamePath))) return false;
    return confirmMissingWads(paths, gamePath);
  };

  // Each Try's refusal for a missing hook DLL, worded as its other ends are.
  const watchNoHookDll = async () => {
    const why = await watchHookDllRefusal();
    return why && STRINGS.WATCH_IN_GAME.failed(why);
  };
  const testNoHookDll = async () => {
    const why = await hookDllRefusal();
    return why && STRINGS.WATCH_IN_GAME.testFailed(why);
  };

  const watch = async (demo, streak) => {
    if (!(await canTry(demo, streak, watchNoHookDll))) return;
    const settings = batchSettingsPayload(getState ? getState() : {});
    if (!settings) return letGo();
    showLine(STRINGS.WATCH_IN_GAME.STEP_PLANNING, 0, 1);
    let unlisten = null;
    let ended = false;
    // A watch whose end never comes (the app lost the game) still lets go.
    const giveUp = setTimeout(() => {
      if (ended) return;
      ended = true;
      endLine(STRINGS.WATCH_IN_GAME.GAVE_UP);
      setBusy(false);
      if (unlisten) unlisten();
    }, WATCH_GIVE_UP_MS);
    try {
      unlisten = await listen('watch_progress', (event) => {
        const step = watchStep(event.payload);
        if (!step || ended) return;
        if (step.ended) {
          ended = true;
          clearTimeout(giveUp);
          endLine(step.text);
          if (step.kind) showToast(step.text, step.kind, step.kind === 'success' ? 4000 : 8000);
          setBusy(false);
          if (unlisten) unlisten();
        } else {
          showLine(step.text, step.done, step.total);
        }
      });
      const open = await gameIsOpen();
      if (!(await mapsReady(streak, settings.game_path, open))) {
        ended = true;
        endLine(STRINGS.WATCH_IN_GAME.MAPS_NOT_STARTED);
        return;
      }
      if (!open && !(await ensureSteamReady())) {
        ended = true;
        endLine(STRINGS.STEAM.BATCH_NOT_STARTED_STATUS);
        return;
      }
      await watchInGame(watchPayload(settings, streak));
    } catch (err) {
      // The backend's `failed` event says it; this covers one that never came.
      if (!ended) {
        ended = true;
        const text = STRINGS.WATCH_IN_GAME.failed(String(err));
        endLine(text);
        showToast(text, 'error', 8000);
      }
    } finally {
      // The pre-roll and the other ends come later, as events; only a watch
      // that ended already lets the buttons go here.
      if (ended) {
        clearTimeout(giveUp);
        setBusy(false);
        if (unlisten) unlisten();
      }
    }
  };

  // Runs the Test Capture's batch; resolves with its takes payload, or null.
  const runTestBatch = async (payload) => {
    const unlistens = [];
    let resolveEnd;
    const done = new Promise((resolve) => { resolveEnd = resolve; });
    let grace = null;
    const finish = (takes) => { clearTimeout(grace); resolveEnd(takes); };
    try {
      unlistens.push(await listen('test_capture_takes_verified', (event) => {
        if (event.payload?.session_id === payload.session_id) finish(event.payload);
      }));
      unlistens.push(await listen('capture_status', (event) => {
        const p = event.payload || {};
        if (p.running) {
          showLine(STRINGS.WATCH_IN_GAME.testRecording(p.status || ''), p.index, p.total);
        } else if (p.cancelled) {
          finish({ cancelled: true });
        } else {
          clearTimeout(grace);
          grace = setTimeout(() => finish(null), TAKES_GRACE_MS);
        }
      }));
      setTestCaptureBatch(true);
      await startCaptureBatch(payload);
      return await done;
    } finally {
      setTestCaptureBatch(false);
      unlistens.forEach((u) => u());
    }
  };

  const testCapture = async (demo, streak) => {
    if (!(await canTry(demo, streak, testNoHookDll))) return;
    const settings = batchSettingsPayload(getState ? getState() : {});
    if (!settings) return letGo();
    const payload = testCapturePayload(settings, streak);
    const clicked = performance.now();
    logFrontendEvent(STRINGS.WATCH_IN_GAME.testLog(demo?.name || streak.source_demo));
    showLine(STRINGS.WATCH_IN_GAME.TEST_STARTING);
    const OUTCOME = STRINGS.WATCH_IN_GAME.TEST_OUTCOME;
    let outcome = OUTCOME.NOT_STARTED;
    try {
      const open = await gameIsOpen();
      if (!(await mapsReady(streak, payload.game_path, open))) {
        endLine(STRINGS.WATCH_IN_GAME.MAPS_NOT_STARTED);
        return;
      }
      if (open) {
        const reusePid = await runningGameForBatch({
          hlae_path: payload.hlae_path,
          game_path: payload.game_path,
          goldsrc_hooks_dll_path: payload.goldsrc_hooks_dll_path,
          resolution_width: payload.resolution_width,
          resolution_height: payload.resolution_height,
        }, payload.capture_mode);
        if (!reusePid) {
          const text = payload.capture_mode === 'obs' ? STRINGS.WATCH_IN_GAME.TEST_OBS_GAME_OPEN : STRINGS.WATCH_IN_GAME.TEST_GAME_OPEN;
          endLine(text);
          showToast(text, 'warning', 8000);
          return;
        }
        payload.reuse_game_pid = reusePid;
      } else if (!(await ensureSteamReady())) {
        endLine(STRINGS.STEAM.BATCH_NOT_STARTED_STATUS);
        return;
      }
      const takes = await runTestBatch(payload);
      const folder = landedTestTake(takes);
      if (takes?.cancelled) {
        outcome = OUTCOME.CANCELLED;
        endLine(STRINGS.WATCH_IN_GAME.TEST_CANCELLED);
      } else if (folder) {
        outcome = OUTCOME.LANDED;
        const text = STRINGS.WATCH_IN_GAME.testLanded(folder);
        endLine(text);
        showToast(text, 'success', 6000);
        revealInExplorer(folder).catch(() => {}); // ipc_bridge.js toasts and logs it; the strip already names the folder.
      } else {
        outcome = OUTCOME.NO_TAKE;
        endLine(STRINGS.WATCH_IN_GAME.TEST_NO_TAKE);
        showToast(STRINGS.WATCH_IN_GAME.TEST_NO_TAKE, 'error', 8000);
      }
    } catch (err) {
      outcome = OUTCOME.FAILED;
      const text = STRINGS.WATCH_IN_GAME.testFailed(String(err));
      endLine(text);
      showToast(text, 'error', 8000);
    } finally {
      logFrontendEvent(STRINGS.WATCH_IN_GAME.testEndLog(outcome, (performance.now() - clicked) / 1000));
      setBusy(false);
    }
  };

  document.addEventListener(TRY_EVENT, (event) => {
    const { action, demo, streak } = event.detail || {};
    if (!streak) return;
    if (action === 'watch') watch(demo, streak);
    else if (action === 'test') testCapture(demo, streak);
  });

}
