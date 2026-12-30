// p47_convert_pane.js
// The Damaged Demos tab's Old Protocol-47 Demos section (#1553): the demos
// in the Target Folder the game's viewdemo refuses, found by the tab's own
// Find, converted in place (the original kept as <name>_p47.dem, the
// converted demo under its name), and Undo, per demo and for the last batch.
// The rules are p47_convert_logic.js; the work is protocol47_convert_manager.rs.

import { listen } from '@tauri-apps/api/event';
import {
  findProtocol47Demos, cancelProtocol47Scan, convertProtocol47Demos, undoProtocol47Convert, protocol47Undoable,
  cancelProtocol47Run, forgetProtocol47Convert, takeProtocol47Recovery,
} from './ipc_bridge.js';
import { escapeHtml } from './html.js';
import { STRINGS } from './strings.js';
import { fileNameOf, shownPath } from './path_display.js';
import { durationTextMs } from './time_format.js';
import { sizeText } from './analyzer_damage.js';
import { themedConfirm } from './themed_confirm.js';
import { showToast } from './toast.js';
import {
  rowNote, tickedByDefault, pickOf, convertResultText, undoResultText, progressView, scanProgressView,
  summaryLine, undoLastConfirm, recoveryToast, convertedNote, entryRefOf, undoOffTitle, forgetResultText,
  waitingForgetResultText,
} from './p47_convert_logic.js';
import { setRepairTabBusy, isOtherPaneBusy, onRepairTabBusyChange } from './repair_tab_busy.js';

/** The Convert or Undo running now, for the close prompt:
 *  `{ kind, done }`, `done` resolving when it ends; null when none runs. */
let current = null;

/** 'convert' or 'undo' while one runs, else null. */
export function p47RunKind() {
  return current?.kind ?? null;
}

/** Asks the running Convert or Undo to stop after the demo it is on, and
 *  resolves when it has (at once when none runs). */
export async function stopP47Run() {
  if (!current) return;
  const { done } = current;
  await cancelProtocol47Run().catch(() => {}); // logged by ipc_bridge
  await done;
}

/** Wires the section. Needs nothing from main.js: it reads the page's
 *  Target Folder, follows the tab's Find and Cancel, and talks to the
 *  backend itself. */
export function createP47ConvertPane() {
  const $ = (sel) => document.querySelector(sel);
  const folderInput = $('#audit-target-folder-input');
  const recursive = $('#repair-recursive');
  const findBtn = $('#repair-find-btn');
  const cancelBtn = $('#repair-cancel-btn');
  const convertBtn = $('#p47-convert-btn');
  const undoLastBtn = $('#p47-undo-last-btn');
  const runCancelBtn = $('#p47-cancel-btn');
  const selectAll = $('#p47-select-all');
  const status = $('#p47-status');
  const body = $('#p47-body');
  const convertedTitle = $('#p47-converted-title');
  const convertedWrap = $('#p47-converted-wrap');
  const convertedBody = $('#p47-converted-body');
  const progress = $('#p47-progress');
  const waitingEl = $('#p47-waiting');
  if (!findBtn || !body || !convertBtn) return null;

  const P = STRINGS.P47;
  let scanning = false;
  let running = null; // 'convert' | 'undo' while a run goes
  let listing = { old: [], converted: [] };
  let undoable = null; // the batch Undo Last Convert puts back
  const rows = new Map();
  if (runCancelBtn) runCancelBtn.title = P.CANCEL_TITLE;

  const refresh = () => {
    const mine = scanning || running !== null;
    setRepairTabBusy('p47', mine);
    // The damaged-demo scan of the same Find still reading the folder, or a
    // repair writing beside a demo: no renames until it ends.
    const busy = mine || isOtherPaneBusy('p47');
    convertBtn.disabled = busy || listing.old.length === 0;
    undoLastBtn.disabled = busy || !undoable;
    if (runCancelBtn) runCancelBtn.disabled = running === null;
    // An Undo whose files are away stays off whatever else runs (#1561).
    convertedBody?.querySelectorAll('button').forEach((b) => { b.disabled = busy || b.dataset.off === '1'; });
    // Find redraws both lists: it waits for both panes.
    findBtn.disabled = !folderInput?.value?.trim() || busy;
  };
  onRepairTabBusyChange(refresh);

  const showProgress = (view) => {
    progress.style.display = '';
    progress.querySelector('.progress-bar-fill').style.width = `${view.pct}%`;
    progress.querySelector('.split-progress-text').textContent = view.text;
  };

  listen('p47_scan_progress', (event) => {
    if (scanning) showProgress(scanProgressView(event.payload));
  }).catch(() => {}); // a progress listener that fails to attach only leaves the bar still
  listen('p47_convert_progress', (event) => {
    if (running) showProgress(progressView(running, event.payload));
  }).catch(() => {}); // a progress listener that fails to attach only leaves the bar still

  /** Shows the last check of converts cut short, once: a toast when it
   *  finished or put back anything, and the steps that still wait. The
   *  start-up one may end before this page listens, so it is also taken
   *  when the pane starts. */
  async function showRecovery() {
    let summary = null;
    try {
      summary = await takeProtocol47Recovery();
    } catch {
      return; // logged by ipc_bridge
    }
    if (!summary) return;
    const toast = recoveryToast(summary);
    if (toast) showToast(toast.text, toast.type, 10000);
    drawWaiting(summary.waiting || []);
  }
  listen('p47_recovered', showRecovery).catch(() => {}); // without it the start-up recovery toast and waiting list do not appear until the pane starts again

  /** The steps cut short that wait (their files away or in use), each with
   *  its reason and a Forget for one that will never come back. */
  function drawWaiting(list) {
    if (!waitingEl) return;
    waitingEl.hidden = list.length === 0;
    waitingEl.innerHTML = list.length ? `<div>${escapeHtml(P.waitingTitle(list.length))}</div>` : '';
    list.forEach((w) => {
      const line = document.createElement('div');
      line.className = 'p47-waiting-row';
      line.innerHTML = `<span title="${escapeHtml(w.why)}">${escapeHtml(shownPath(w.path))}: ${escapeHtml(w.why)}</span>
        <button type="button" class="p47-waiting-forget-btn" title="${escapeHtml(P.WAITING_FORGET_TITLE)}">${escapeHtml(P.FORGET_BUTTON)}</button>`;
      line.querySelector('button').addEventListener('click', async () => {
        try {
          const count = await forgetProtocol47Convert([entryRefOf(w)]);
          line.remove();
          status.textContent = waitingForgetResultText(fileNameOf(w.path), count);
          if (!waitingEl.querySelector('.p47-waiting-row')) drawWaiting([]);
        } catch (err) {
          status.textContent = P.forgetFailed(err);
        }
      });
      waitingEl.appendChild(line);
    });
  }

  async function refreshUndoLast() {
    try {
      undoable = await protocol47Undoable();
      undoLastBtn.title = undoable
        ? P.undoLastTitle(undoable.count, new Date(undoable.created_unix_secs * 1000).toLocaleString())
        : P.NOTHING_TO_UNDO;
    } catch {
      undoable = null; // logged by ipc_bridge
    }
    refresh();
  }

  /** Lists the folder again; resolves the line saying what it found, or
   *  null when it didn't run. */
  async function relist() {
    const folder = folderInput?.value?.trim();
    if (!folder || running) return null;
    scanning = true;
    body.innerHTML = '';
    rows.clear();
    listing = { old: [], converted: [] };
    drawConverted();
    refresh();
    showProgress(scanProgressView(null));
    try {
      listing = await findProtocol47Demos(folder, !!recursive?.checked);
      listing.old.forEach(addRow);
      drawConverted();
      const cancelled = cancelBtn?.dataset.cancelled === '1';
      if (cancelled) return P.cancelledFound(listing.old.length);
      return listing.old.length || listing.converted.length ? P.found(listing.old.length, listing.converted.length) : P.none;
    } catch (err) {
      return P.scanFailed(err);
    } finally {
      scanning = false;
      progress.style.display = 'none';
      // Find puts right a run an earlier Studio left cut short, which can
      // change what Undo Last Convert offers.
      await refreshUndoLast();
    }
  }

  async function find() {
    const line = await relist();
    if (line) status.textContent = line;
  }

  // The tab's Find lists both kinds; its Cancel stops this search too.
  findBtn.addEventListener('click', find);
  cancelBtn?.addEventListener('click', () => {
    if (scanning) cancelProtocol47Scan().catch(() => {}); // best-effort cancel: the job ends or fails by itself, nothing to add
  });
  runCancelBtn?.addEventListener('click', () => {
    if (!running) return;
    runCancelBtn.disabled = true;
    status.textContent = P.CANCELLING;
    cancelProtocol47Run().catch(() => {}); // logged by ipc_bridge
  });
  selectAll?.addEventListener('change', () => {
    rows.forEach((r) => { r.tick.checked = selectAll.checked; });
  });

  function addRow(d) {
    const tr = document.createElement('tr');
    tr.dataset.demoPath = d.path;
    const note = rowNote(d);
    tr.innerHTML = `
      <td><input type="checkbox" class="p47-tick" ${tickedByDefault(d) ? 'checked' : ''} /></td>
      <td><span title="${escapeHtml(shownPath(d.path))}">${escapeHtml(fileNameOf(d.path))}</span></td>
      <td>${escapeHtml(sizeText(d.size_bytes))}</td>
      <td${note?.title ? ` title="${escapeHtml(note.title)}"` : ''}>${note ? escapeHtml(note.text) : ''}</td>
      <td class="p47-result"></td>`;
    rows.set(d.path, { tick: tr.querySelector('.p47-tick'), result: tr.querySelector('.p47-result'), demo: d });
    body.appendChild(tr);
  }

  function drawConverted() {
    if (!convertedBody) return;
    convertedBody.innerHTML = '';
    const list = listing.converted || [];
    convertedTitle.hidden = list.length === 0;
    convertedWrap.hidden = list.length === 0;
    list.forEach((c) => {
      const tr = document.createElement('tr');
      tr.dataset.demoPath = c.path;
      const note = convertedNote(c);
      const undoOff = undoOffTitle(c);
      tr.innerHTML = `
        <td><span title="${escapeHtml(shownPath(c.path))}">${escapeHtml(fileNameOf(c.path))}</span></td>
        <td><span title="${escapeHtml(shownPath(c.kept))}">${escapeHtml(fileNameOf(c.kept))}</span>${note
    ? ` <span class="${note.cls}" title="${escapeHtml(note.title)}">(${escapeHtml(note.text)})</span>` : ''}</td>
        <td><button type="button" class="p47-undo-btn"${undoOff ? ` data-off="1" title="${escapeHtml(undoOff)}"` : ''}>${escapeHtml(P.UNDO_BUTTON)}</button>
          <button type="button" class="p47-forget-btn" title="${escapeHtml(P.FORGET_TITLE)}">${escapeHtml(P.FORGET_BUTTON)}</button>
          <span class="p47-undo-result"></span></td>`;
      const result = tr.querySelector('.p47-undo-result');
      tr.querySelector('.p47-undo-btn').addEventListener('click', () => runUndo([entryRefOf(c)], (o) => {
        result.textContent = undoResultText(c.path, o) || '';
      }));
      tr.querySelector('.p47-forget-btn').addEventListener('click', () => forget(c));
      convertedBody.appendChild(tr);
    });
    refresh();
  }

  /** Stops offering Undo for one converted demo, then lists again. */
  async function forget(c) {
    try {
      const count = await forgetProtocol47Convert([entryRefOf(c)]);
      await relist();
      status.textContent = forgetResultText(fileNameOf(c.path), count);
    } catch (err) {
      status.textContent = P.forgetFailed(err);
    }
  }

  /** Runs one Convert or Undo with its bar, then its last line. */
  async function run(kind, call, onOutcome) {
    running = kind;
    refresh();
    showProgress(progressView(kind, null));
    const started = Date.now();
    let finish;
    current = { kind, done: new Promise((resolve) => { finish = resolve; }) };
    try {
      const outcome = await call();
      onOutcome(outcome);
      status.textContent = summaryLine(kind, outcome, durationTextMs(Date.now() - started));
      const n = outcome.done.length;
      if (outcome.stopped) showToast(P.stoppedToast(n), 'error');
      else if (n > 0) showToast(kind === 'undo' ? P.undoneToast(n) : P.convertedToast(n), 'success');
      return outcome;
    } catch (err) {
      status.textContent = kind === 'undo' ? P.undoFailed(err) : P.failed(err);
      return null;
    } finally {
      running = null;
      current = null;
      finish();
      progress.style.display = 'none';
      await refreshUndoLast();
    }
  }

  convertBtn.addEventListener('click', async () => {
    const picked = listing.old.filter((d) => rows.get(d.path)?.tick.checked);
    if (picked.length === 0) {
      status.textContent = P.NOTHING_TICKED;
      return;
    }
    const ok = await themedConfirm(P.CONFIRM_MESSAGE, { title: P.CONFIRM_TITLE(picked.length), confirmLabel: P.CONFIRM_OK });
    if (!ok) return;
    const showResults = (o) => picked.forEach((d) => {
      const row = rows.get(d.path);
      const text = convertResultText(d.path, o);
      if (row && text) row.result.textContent = text;
    });
    const outcome = await run('convert', () => convertProtocol47Demos(picked.map(pickOf)), showResults);
    // The converted demos leave the list and join Converted here; the
    // skipped ones stay, with their reasons. The run's own line stays.
    if (outcome?.done.length) {
      const line = status.textContent;
      await relist();
      showResults(outcome);
      status.textContent = line;
    }
  });

  async function runUndo(demos, onOutcome) {
    const outcome = await run('undo', () => undoProtocol47Convert(demos), onOutcome);
    // The run's own line stays; the lists show where each demo is now.
    if (outcome?.done.length) {
      const line = status.textContent;
      await relist();
      status.textContent = line;
    }
  }
  undoLastBtn.addEventListener('click', async () => {
    if (!undoable) return;
    const when = new Date(undoable.created_unix_secs * 1000).toLocaleString();
    const { title, message } = undoLastConfirm(undoable, when);
    const ok = await themedConfirm(message, { title, confirmLabel: P.UNDO_LAST_CONFIRM_OK });
    if (ok) await runUndo(null, () => {});
  });

  refreshUndoLast();
  showRecovery();
  return { refresh };
}
