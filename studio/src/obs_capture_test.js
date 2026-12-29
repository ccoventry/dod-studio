// obs_capture_test.js
// "Test OBS capture" and "Find my highest steady FPS" (#646), beside the OBS
// settings. Each test clip is a normal one-clip OBS batch of the demo that
// ships with Studio (`obs_test_clip`), at the current settings, so what it
// measures is what a real batch would do. While it records, the backend
// watches OBS's frame counters; afterwards it reads the file for repeated
// frames and sound (`obs_test_analyze`), and the clip is deleted. The
// decisions live in obs_capture_test_logic.js.

import { listen } from '@tauri-apps/api/event';
import {
  startCaptureBatch, cancelCaptureBatch, checkEngineProcesses,
  obsTestClip, obsTestWatchStart, obsTestAnalyze, obsTestCancel, obsTestDeleteTake,
} from './ipc_bridge.js';
import { batchSettingsPayload, isCaptureRunning } from './capture_pane.js';
import { runObsConnectionTest, launchObsAndRetry } from './obs_connection_ui.js';
import { isObsConnected } from './obs_status.js';
import { ensureSteamReady } from './steam_guard.js';
import { setObsTestBatch } from './obs_test_flag.js';
import { numberField } from './number_field.js';
import { pickPath } from './pick_path.js';
import { watchWork } from './running_work.js';
import { STRINGS } from './strings.js';
import {
  FPS_LADDER, CLIP_SECONDS, pct, levelName, ladderStops, recommendedRate, ladderSummary, stepLines, testSessionId,
  gameCell, FRAME_TIMES_ON, FRAME_TIMES_OFF,
} from './obs_capture_test_logic.js';
import { fileNameOf } from './path_display.js';

/** How long after the batch's last status line its takes may still arrive. */
const TAKES_GRACE_MS = 5000;

/**
 * Wires the test buttons. `getState()` gives `{ targetDrives }` (Capture
 * Output, where the test clip is recorded before it's deleted); `persist()`
 * saves settings after "Use N fps".
 */
export function createObsCaptureTest({ getState, persist }) {
  const el = (id) => document.getElementById(id);
  const testBtn = el('obs-capture-test-btn');
  const ladderBtn = el('obs-fps-ladder-btn');
  const stopBtn = el('obs-test-stop-btn');
  const longBox = el('obs-test-long');
  const panel = el('obs-test-panel');
  const stepEl = el('obs-test-step');
  const bar = el('obs-test-bar');
  const barFill = el('obs-test-bar-fill');
  const resultEl = el('obs-test-result');
  const tbody = el('obs-test-rows');
  const table = el('obs-test-table');
  const applyBtn = el('obs-test-apply-btn');
  if (!testBtn || !ladderBtn || !panel) return { isRunning: () => false };

  let running = false;
  let stopRequested = false;
  let batchActive = false;
  let applyRate = null;

  // Each step names itself; `done`/`total` give the bar real progress, and
  // without them it slides (the step can't be measured).
  const step = (text, done = null, total = null) => {
    stepEl.textContent = text;
    bar.hidden = false;
    const measured = Number.isFinite(done) && Number.isFinite(total) && total > 0;
    bar.classList.toggle('indeterminate', !measured);
    barFill.style.width = measured ? `${Math.min(100, (done / total) * 100)}%` : '';
  };

  const setRunning = (value) => {
    running = value;
    testBtn.disabled = value;
    ladderBtn.disabled = value;
    if (longBox) longBox.disabled = value;
    stopBtn.hidden = !value;
    stopBtn.disabled = false;
    if (!value) {
      bar.hidden = true;
      stepEl.textContent = '';
    }
  };

  const showResult = (lines, kind = 'info') => {
    resultEl.textContent = lines.join('\n');
    resultEl.dataset.kind = kind;
  };

  const addRow = ({ rate, verdict, file, game }) => {
    table.hidden = false;
    const tr = document.createElement('tr');
    tr.dataset.level = verdict.level;
    const sound = verdict.sound === 'ok' ? STRINGS.OBS_TEST.SOUND_CELL_OK
      : verdict.sound === 'missing' ? STRINGS.OBS_TEST.SOUND_CELL_MISSING : STRINGS.OBS_TEST.SOUND_CELL_SILENT;
    [String(rate), levelName(verdict.level), pct(verdict.skipped_share), pct(verdict.missed_share),
      pct(verdict.repeated_share), gameCell(game), file?.audio_peak_db != null && verdict.sound === 'ok' ? `${sound} (${Number(file.audio_peak_db).toFixed(1)} dB)` : sound]
      .forEach((text) => {
        const td = document.createElement('td');
        td.textContent = text;
        tr.appendChild(td);
      });
    tbody.appendChild(tr);
  };

  const obsConnection = () => ({
    host: document.querySelector('#config-obs-host')?.value?.trim() || '127.0.0.1',
    port: parseInt(document.querySelector('#config-obs-port')?.value, 10) || 4455,
    password: document.querySelector('#config-obs-password')?.value || '',
  });

  // The checks Start Capture Batch makes that apply here. Returns the reason
  // the test can't run, or null.
  const precheck = async () => {
    if (isCaptureRunning()) return STRINGS.OBS_TEST.BATCH_RUNNING;
    step(STRINGS.OBS_TEST.CHECKING_OBS);
    await runObsConnectionTest({ auto: true });
    // Stop, before each check that would start OBS or Steam.
    if (stopRequested) return STRINGS.OBS_TEST.STOPPED;
    if (!isObsConnected() && !(await launchObsAndRetry())) return STRINGS.OBS_TEST.OBS_NOT_CONNECTED;
    step(STRINGS.OBS_TEST.CHECKING_GAME);
    let gameOpen = false;
    try {
      gameOpen = await checkEngineProcesses();
    } catch {
      // Toasted by ipc_bridge.js; the batch's own check still runs.
    }
    if (stopRequested) return STRINGS.OBS_TEST.STOPPED;
    if (gameOpen) return STRINGS.OBS_TEST.GAME_OPEN;
    if (!(await ensureSteamReady())) return STRINGS.STEAM.BATCH_NOT_STARTED_STATUS;
    return null;
  };

  // Runs the clip's batch and resolves with `{ status, takes }` once it ends:
  // `takes` is its `obs_test_takes_verified` payload, null when none came.
  const runBatch = async (payload, rate, prefix) => {
    const unlisten = [];
    let resolveEnd;
    const ended = new Promise((resolve) => { resolveEnd = resolve; });
    let lastStatus = null;
    let grace = null;
    const finish = (takes) => {
      clearTimeout(grace);
      resolveEnd({ status: lastStatus, takes });
    };
    try {
      unlisten.push(await listen('obs_test_takes_verified', (event) => {
        if (event.payload?.session_id === payload.session_id) finish(event.payload);
      }));
      unlisten.push(await listen('capture_status', (event) => {
        const p = event.payload || {};
        if (p.running) {
          step(prefix + STRINGS.OBS_TEST.recording(rate, p.status));
        } else {
          lastStatus = p;
          grace = setTimeout(() => finish(null), TAKES_GRACE_MS);
        }
      }));
      // Stop pressed during the checks: no game starts.
      if (stopRequested) return {};
      setObsTestBatch(true);
      batchActive = true;
      await startCaptureBatch(payload);
      return await ended;
    } finally {
      batchActive = false;
      setObsTestBatch(false);
      unlisten.forEach((u) => u());
    }
  };

  // One test clip at `rate`: `{ rate, verdict, file, recording }`, or
  // `{ rate, error }`.
  const runClip = async (rate, prefix) => {
    step(prefix + STRINGS.OBS_TEST.PREPARING_CLIP);
    const settings = batchSettingsPayload(getState ? getState() : {});
    if (!settings) return { rate, error: STRINGS.CAPTURE.NO_CAPTURE_OUTPUT_DIR };
    const seconds = longBox?.checked ? CLIP_SECONDS.long : CLIP_SECONDS.short;
    let takeFolder = null;
    try {
      // `data-demo`: the demo "Use another demo…" picked, else the bundled one.
      const clip = await obsTestClip(seconds, panel.dataset.demo || null);
      const payload = {
        ...settings,
        capture_mode: 'obs',
        obs_capture_fps: rate,
        streaks: [clip.streak],
        pre_roll_seconds: clip.pre_roll,
        post_roll_seconds: clip.post_roll,
        session_id: testSessionId(rate),
        // The hook times the game's own frames over the clip (#646).
        custom_commands: [
          ...(settings.custom_commands || []),
          { command: FRAME_TIMES_ON, relation: 'Before', offset_seconds: clip.pre_roll },
          { command: FRAME_TIMES_OFF, relation: 'After', offset_seconds: clip.post_roll },
        ],
      };
      // `data-fps-max` sets the game's fps_max for the clip in place of OBS
      // mode's own (twice the rate): also not in the UI, it is how other
      // rules are measured against that one. Before the recording starts and
      // after the pre-roll's `sys_normal_speed` puts the usual one back.
      if (panel.dataset.fpsMax) {
        payload.custom_commands.push({ command: `fps_max ${panel.dataset.fpsMax}`, relation: 'Before', offset_seconds: clip.pre_roll + 1.5 });
      }
      const conn = obsConnection();
      await obsTestWatchStart(conn.host, conn.port, conn.password);
      const { status, takes } = await runBatch(payload, rate, prefix);
      // Before the stop is looked at, so a stopped test's clip is deleted too.
      const block = (takes?.blocks || [])[0];
      takeFolder = block?.take_folder || null;
      if (stopRequested) return { rate, error: STRINGS.OBS_TEST.STOPPED };
      if (!block?.captured) {
        return { rate, error: takes ? STRINGS.OBS_TEST.NO_TAKE : STRINGS.OBS_TEST.batchEnded(status?.status || '') };
      }
      step(prefix + STRINGS.OBS_TEST.readingClip(0, 0));
      const unlistenProgress = await listen('obs_test_progress', (event) => {
        const p = event.payload || {};
        step(prefix + STRINGS.OBS_TEST.readingClip(p.done || 0, p.total || 0), p.done, p.total);
      });
      let result;
      try {
        result = await obsTestAnalyze(takeFolder, document.querySelector('#ffmpeg-override-path-input')?.value?.trim() || null, rate);
      } finally {
        unlistenProgress();
      }
      return { rate, ...result };
    } catch (err) {
      return { rate, error: stopRequested ? STRINGS.OBS_TEST.STOPPED : String(err) };
    } finally {
      obsTestCancel().catch(() => {}); // best-effort cancel: the job ends or fails by itself, nothing to add
      if (takeFolder) {
        step(prefix + STRINGS.OBS_TEST.DELETING);
        await obsTestDeleteTake(takeFolder).catch((err) => console.error('OBS test: delete the clip:', err));
      }
    }
  };

  const quality = () => document.querySelector('#config-obs-recording-quality')?.value || 'standard';

  const begin = async () => {
    stopRequested = false;
    applyRate = null;
    applyBtn.hidden = true;
    tbody.replaceChildren();
    table.hidden = true;
    resultEl.textContent = '';
    panel.hidden = false;
    setRunning(true);
    const refusal = await precheck();
    if (refusal) {
      showResult([refusal], 'error');
      setRunning(false);
      return false;
    }
    return true;
  };

  testBtn.addEventListener('click', async () => {
    if (running || !(await begin())) return;
    const rate = numberField('#config-obs-capture-fps', 120, { integer: true, positive: true });
    try {
      const r = await runClip(rate, '');
      if (r.error) {
        showResult([STRINGS.OBS_TEST.failed(r.error)], 'error');
      } else {
        addRow(r);
        showResult(stepLines(r, quality()), r.verdict.level);
      }
    } finally {
      setRunning(false);
    }
  });

  ladderBtn.addEventListener('click', async () => {
    if (running || !(await begin())) return;
    const q = quality();
    const ownDemo = !!panel.dataset.demo;
    const results = [];
    try {
      for (let i = 0; i < FPS_LADDER.length && !stopRequested; i++) {
        const rate = FPS_LADDER[i];
        const r = await runClip(rate, STRINGS.OBS_TEST.ladderStep(i + 1, FPS_LADDER.length, rate));
        results.push(r);
        if (r.verdict) addRow(r);
        if (ladderStops(results)) break;
      }
      const lines = ladderSummary(results, q, { ownDemo });
      const err = results.find((r) => r.error);
      if (err) lines.push(STRINGS.OBS_TEST.failed(err.error));
      const rec = recommendedRate(results, { ownDemo });
      showResult(lines, rec == null ? 'not_steady' : 'steady');
      const current = numberField('#config-obs-capture-fps', 120, { integer: true, positive: true });
      if (rec != null && rec.rate !== current) {
        applyRate = rec.rate;
        applyBtn.textContent = STRINGS.OBS_TEST.applyButton(rec.rate);
        applyBtn.hidden = false;
      }
    } finally {
      // OBS's profile was set to each rate in turn: back to the user's.
      step(STRINGS.OBS_TEST.RESTORING);
      await runObsConnectionTest({ auto: true }).catch(() => {}); // runObsConnectionTest catches its own failure and shows it in the pane
      setRunning(false);
    }
  });

  // "Use another demo…": the test then records the busiest stretch of it.
  const demoName = el('obs-test-demo-name');
  const demoPickBtn = el('obs-test-demo-pick-btn');
  const demoResetBtn = el('obs-test-demo-reset-btn');
  const showDemo = () => {
    const demo = panel.dataset.demo;
    if (demoName) demoName.textContent = demo ? fileNameOf(demo) : STRINGS.OBS_TEST.DEMO_BUNDLED;
    if (demoName) demoName.title = demo || '';
    if (demoResetBtn) demoResetBtn.hidden = !demo;
    // The bundled demo's clip is about a minute already, so "1-minute clips"
    // only shows for a demo of the player's own.
    const longLabel = el('obs-test-long-label');
    if (longLabel) longLabel.hidden = !demo;
    if (!demo && longBox) longBox.checked = false;
  };
  demoPickBtn?.addEventListener('click', async () => {
    const picked = await pickPath({
      field: 'obs_test.demo',
      multiple: false,
      filters: [{ name: STRINGS.MAIN.DEMO_FILES_FILTER_NAME, extensions: ['dem'] }],
      title: STRINGS.OBS_TEST.DEMO_DIALOG_TITLE,
    }).catch(() => null);
    if (typeof picked === 'string' && picked) {
      panel.dataset.demo = picked;
      showDemo();
    }
  });
  demoResetBtn?.addEventListener('click', () => {
    delete panel.dataset.demo;
    showDemo();
  });

  // The whole test: it also deletes its clips and sets OBS back to the user's rate.
  watchWork('obsTest', () => running, () => stopBtn.click());

  stopBtn.addEventListener('click', () => {
    stopRequested = true;
    stopBtn.disabled = true;
    obsTestCancel().catch(() => {}); // best-effort cancel: the job ends or fails by itself, nothing to add
    if (batchActive) cancelCaptureBatch().catch(() => {}); // best-effort cancel: the job ends or fails by itself, nothing to add
  });

  applyBtn.addEventListener('click', () => {
    const input = document.querySelector('#config-obs-capture-fps');
    if (!input || applyRate == null) return;
    input.value = String(applyRate);
    ['input', 'change'].forEach((t) => input.dispatchEvent(new Event(t, { bubbles: true })));
    if (persist) persist();
    showResult([...resultEl.textContent.split('\n'), STRINGS.OBS_TEST.applied(applyRate)], 'steady');
    applyBtn.hidden = true;
    runObsConnectionTest({ auto: true }).catch(() => {}); // runObsConnectionTest catches its own failure and shows it in the pane
  });

  return { isRunning: () => running };
}
