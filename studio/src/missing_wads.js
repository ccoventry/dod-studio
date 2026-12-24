// missing_wads.js
// A map that takes a texture from a WAD file the game can't find stops the
// game with a Fatal Error as it loads ("WARNING: couldn't open anjou2.wad",
// #1592). The backend finds such maps (native::maps::map_wads) and gets the
// WADs into dod_addon (native::maps::wad_fetch); this asks before Launch
// Preview and a capture batch, leaves the demos out of a Review, shows the
// download's progress with a Cancel, and offers the fix when the game's
// error box appears anyway. A mirror that sends nothing for a while gives up
// by itself (wad_fetch, #1616), so a stall never holds the queue.

import { listen } from '@tauri-apps/api/event';
import { cancelWadDownload, demoMissingWads, fetchMissingWads, logFrontendEvent } from './ipc_bridge.js';
import { themedConfirm } from './themed_confirm.js';
import { showToast } from './toast.js';
import { downloadJobId, showBytes, showSliding } from './download_progress.js';
import { STRINGS } from './strings.js';
import { groupByMap, reviewLeftOutLine, stillMissing, wadFromErrorText, wadProgressLine, wadsOf } from './missing_wads_logic.js';

const CHOICE = Object.freeze({ GET: 'get', ANYWAY: 'anyway' });
// A failure names the mirror's answer and where it looked: long enough to read.
const ERROR_TOAST_MS = 10000;

// Told the names of the WADs each download got, whoever started it, so the
// Maps needed banner drops rows the ask or a toast fixed (#1594 review).
const arrivedListeners = new Set();

/** Calls `fn(names)` with the WADs every later download gets. */
export function onWadsArrived(fn) {
  arrivedListeners.add(fn);
  return () => arrivedListeners.delete(fn);
}

/** The panel that shows a download's step, bar and Cancel, bottom left,
 *  made on first use and removed when the download ends. */
function progressPanel(onCancel) {
  const panel = document.createElement('div');
  panel.id = 'wad-download-status';
  panel.style.cssText =
    'position: fixed; bottom: 20px; left: 20px; z-index: 9999; display: flex; align-items: center; gap: 8px; ' +
    'padding: 8px 12px; border-radius: 4px; background: var(--warn-note-bg); color: var(--warn-note-text); ' +
    'border: 1px solid var(--warn-note-border); font-size: 12px;';
  panel.innerHTML =
    '<span id="wad-download-line"></span><progress id="wad-download-bar" style="width:160px;"></progress>' +
    '<button id="wad-download-cancel" type="button"></button>';
  const cancel = panel.querySelector('#wad-download-cancel');
  cancel.textContent = STRINGS.MAP_WADS.CANCEL_BUTTON;
  cancel.addEventListener('click', onCancel);
  document.body.appendChild(panel);
  return panel;
}

let running = null;

/** Settles when `signal` fires; never without one. */
function aborted(signal) {
  if (!signal) return new Promise(() => {});
  return new Promise((resolve) => signal.addEventListener('abort', resolve, { once: true }));
}

/**
 * Gets `wads` into dod_addon for the install `gamePath` points at, showing
 * each one's step, bar and a Cancel until the last ends, a toast per WAD,
 * and log lines from the backend. One download at a time: a second call
 * while one runs waits for it. `signal` (an AbortSignal) cancels this call
 * like its Cancel button, or skips it when it fires while the call waits.
 * Resolves to the WADs still missing (empty when every one arrived).
 */
export async function fetchWads(wads, gamePath, { get = (...a) => fetchMissingWads(...a), toast = showToast, cancel = (...a) => cancelWadDownload(...a), signal = null } = {}) {
  // Two downloads of one WAD would race onto the same file. A signal that
  // fires while this waits ends the wait at once: nothing of it runs yet.
  while (running && !signal?.aborted) await Promise.race([running.catch(() => {}), aborted(signal)]); // only waits for the earlier download to end; its own caller reports its error
  if (signal?.aborted) return [...wads];
  const job = runDownload(wads, gamePath, { get, toast, cancel, signal });
  running = job;
  try {
    return await job;
  } finally {
    running = null;
  }
}

// The backend logs each WAD and how long it all took (wad_fetch::fetch_wads).
async function runDownload(wads, gamePath, { get, toast, cancel, signal }) {
  if (!wads.length) return [];
  const job = downloadJobId();
  let cancelled = false;
  const stop = () => {
    if (cancelled) return;
    cancelled = true;
    if (line) line.textContent = STRINGS.MAP_WADS.CANCELLING_LINE;
    if (button) button.disabled = true;
    showSliding(bar);
    cancel(job);
  };
  const panel = typeof document !== 'undefined' ? progressPanel(stop) : null;
  const line = panel?.querySelector('#wad-download-line');
  const bar = panel?.querySelector('#wad-download-bar');
  const button = panel?.querySelector('#wad-download-cancel');
  signal?.addEventListener('abort', stop);
  const show = (event) => {
    if (cancelled) return;
    if (line) line.textContent = wadProgressLine(wads[0], 1, wads.length, event);
    if (event?.total) showBytes(bar, event.done, event.total);
    else showSliding(bar);
  };
  show(null);
  let unlisten = null;
  try {
    unlisten = await listen('wad_download_progress', (event) => show(event.payload));
  } catch (err) {
    console.error('Failed to listen for wad_download_progress:', err);
  }
  let results = [];
  try {
    results = await get(wads, gamePath, job);
  } catch (err) {
    toast(STRINGS.MAP_WADS.failedToast(wads.join(', '), err), 'error', ERROR_TOAST_MS);
  } finally {
    unlisten?.();
    signal?.removeEventListener('abort', stop);
    panel?.remove();
  }
  const leftOut = (results || []).filter((r) => r.cancelled).map((r) => r.name);
  for (const r of results || []) {
    if (r.cancelled) continue;
    if (r.error) toast(STRINGS.MAP_WADS.failedToast(r.name, r.error), 'error', ERROR_TOAST_MS);
    else toast(STRINGS.MAP_WADS.gotToast(r.name, r.source), 'success');
  }
  if (leftOut.length) toast(STRINGS.MAP_WADS.cancelledToast(leftOut), 'info');
  const missing = stillMissing(wads, results);
  const arrived = wads.filter((w) => !missing.includes(w));
  if (arrived.length) arrivedListeners.forEach((fn) => fn(arrived));
  return missing;
}

/** What the backend says about `demoPaths`; an empty list when the check
 *  itself fails, which never blocks a launch. */
async function check(demoPaths, gamePath, find) {
  if (!gamePath || !Array.isArray(demoPaths) || demoPaths.length === 0) return [];
  try {
    const found = await find(demoPaths, gamePath);
    return Array.isArray(found) ? found : [];
  } catch {
    return [];
  }
}

/**
 * Before Launch Preview or a capture batch: when a demo's map is missing a
 * WAD, asks whether to get it first, go on anyway or cancel. Resolves true
 * to go on: nothing is missing, the check failed, every WAD arrived, or the
 * user chose to anyway.
 */
export async function confirmMissingWads(demoPaths, gamePath, { find = (...a) => demoMissingWads(...a), confirm = themedConfirm, get = fetchWads } = {}) {
  const found = await check(demoPaths, gamePath, find);
  if (found.length === 0) return true;
  const S = STRINGS.MAP_WADS;
  const maps = groupByMap(found);
  const answer = await confirm(S.MESSAGE, {
    title: S.title(maps.length),
    cancelLabel: S.CANCEL,
    choices: [
      { id: CHOICE.GET, label: S.GET_AND_START },
      { id: CHOICE.ANYWAY, label: S.START_ANYWAY },
    ],
    details: maps.map((m) => ({ primary: m.map, secondary: S.detail(m.wads, m.demos) })),
  });
  // A log from someone whose game then stopped shows they were warned.
  logFrontendEvent(S.askAnsweredLog(maps.map((m) => m.map), wadsOf(found), answer));
  if (answer === CHOICE.ANYWAY) return true;
  if (answer !== CHOICE.GET) return false;
  const missing = await get(wadsOf(found), gamePath);
  if (missing.length === 0) return true;
  showToast(S.stillMissing(missing), 'error', 8000);
  return false;
}

/**
 * Before Review sends its list: the demos of `demoPaths` whose map is
 * missing a WAD, which the review leaves out. Says which in a toast (with
 * a Get WADs button) and the activity log. Resolves to their paths, an
 * empty set when there are none or the check failed.
 */
export async function leaveOutOfReview(demoPaths, gamePath, { find = (...a) => demoMissingWads(...a), toast = showToast, log = (...a) => logFrontendEvent(...a), get = fetchWads } = {}) {
  const found = await check(demoPaths, gamePath, find);
  const line = reviewLeftOutLine(found);
  if (!line) return new Set();
  log(line);
  toast(line, 'warning', 12000, {
    action: { label: STRINGS.MAP_WADS.GET_BUTTON, onClick: () => get(wadsOf(found), gamePath) },
  });
  return new Set(found.map((d) => d.demoPath));
}

/**
 * The game's error box after a preview or Launch Game. When it is the
 * missing-WAD Fatal Error, the toast names the WAD and offers to get it;
 * any other box shows as it is. `getGamePath` is read when the button is
 * clicked, not when the box shows. Returns whether it was a missing WAD.
 */
export function showErrorBox(text, getGamePath, { toast = showToast, get = fetchWads } = {}) {
  const wad = wadFromErrorText(text);
  if (!wad) {
    toast(String(text || ''), 'error', 15000);
    return false;
  }
  toast(STRINGS.MAP_WADS.errorBoxToast(wad), 'error', 15000, {
    action: { label: STRINGS.MAP_WADS.getOne(wad), onClick: () => get([wad], getGamePath()) },
  });
  return true;
}
