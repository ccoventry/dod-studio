// p47_convert_pane.js
// The Damaged Demos tab's Old Protocol-47 Demos section (#1553): the demos
// in the Target Folder the game's viewdemo refuses, found by the tab's own
// Find, converted in place (the original kept as <name>_p47.dem, the
// converted demo under its name), and Undo, per demo and for the last batch.
// The rules are p47_convert_logic.js; the work is protocol47_convert_manager.rs.

import { listen } from '@tauri-apps/api/event';
import {
  findProtocol47Demos, cancelProtocol47Scan, convertProtocol47Demos, undoProtocol47Convert, protocol47Undoable,
} from './ipc_bridge.js';
import { escapeHtml } from './html.js';
import { STRINGS } from './strings.js';
import { fileNameOf } from './path_display.js';
import { durationTextMs } from './time_format.js';
import { sizeText } from './analyzer_damage.js';
import { themedConfirm } from './themed_confirm.js';
import { showToast } from './toast.js';
import {
  rowNote, tickedByDefault, pickOf, convertResultText, undoResultText, progressView, summaryLine,
} from './p47_convert_logic.js';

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
  const selectAll = $('#p47-select-all');
  const status = $('#p47-status');
  const body = $('#p47-body');
  const convertedTitle = $('#p47-converted-title');
  const convertedWrap = $('#p47-converted-wrap');
  const convertedBody = $('#p47-converted-body');
  const progress = $('#p47-progress');
  if (!findBtn || !body || !convertBtn) return null;

  const P = STRINGS.P47;
  let scanning = false;
  let running = null; // 'convert' | 'undo' while a run goes
  let listing = { old: [], converted: [] };
  const rows = new Map();

  const refresh = () => {
    const busy = scanning || running !== null;
    convertBtn.disabled = busy || listing.old.length === 0;
    undoLastBtn.disabled = busy || undoLastBtn.dataset.undoable !== '1';
    convertedBody?.querySelectorAll('button').forEach((b) => { b.disabled = busy; });
    // Find redraws both lists, so it waits while a run moves files.
    if (running) findBtn.disabled = true;
  };

  const showProgress = (view) => {
    progress.style.display = '';
    progress.querySelector('.progress-bar-fill').style.width = `${view.pct}%`;
    progress.querySelector('.split-progress-text').textContent = view.text;
  };

  listen('p47_scan_progress', (event) => {
    if (!scanning) return;
    const { done, total, demo } = event.payload || {};
    showProgress({ pct: total ? Math.round((done / total) * 100) : 0, text: P.scanning(done, total, demo || '') });
  }).catch(() => {});
  listen('p47_convert_progress', (event) => {
    if (running) showProgress(progressView(running, event.payload));
  }).catch(() => {});

  async function refreshUndoLast() {
    try {
      const batch = await protocol47Undoable();
      undoLastBtn.dataset.undoable = batch ? '1' : '';
      undoLastBtn.title = batch
        ? P.undoLastTitle(batch.count, new Date(batch.created_unix_secs * 1000).toLocaleString())
        : P.NOTHING_TO_UNDO;
    } catch {
      undoLastBtn.dataset.undoable = ''; // logged by ipc_bridge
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
    showProgress({ pct: 0, text: P.scanning(0, 0, '') });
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
      refresh();
    }
  }

  async function find() {
    const line = await relist();
    if (line) status.textContent = line;
  }

  // The tab's Find lists both kinds; its Cancel stops this search too.
  findBtn.addEventListener('click', find);
  cancelBtn?.addEventListener('click', () => {
    if (scanning) cancelProtocol47Scan().catch(() => {});
  });
  selectAll?.addEventListener('change', () => {
    rows.forEach((r) => { r.tick.checked = selectAll.checked; });
  });

  function addRow(d) {
    const tr = document.createElement('tr');
    const note = rowNote(d);
    tr.innerHTML = `
      <td><input type="checkbox" class="p47-tick" ${tickedByDefault(d) ? 'checked' : ''} /></td>
      <td><span title="${escapeHtml(d.path)}">${escapeHtml(fileNameOf(d.path))}</span></td>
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
      tr.innerHTML = `
        <td><span title="${escapeHtml(c.path)}">${escapeHtml(fileNameOf(c.path))}</span></td>
        <td><span title="${escapeHtml(c.kept)}">${escapeHtml(fileNameOf(c.kept))}</span></td>
        <td><button type="button" class="p47-undo-btn">${escapeHtml(P.UNDO_BUTTON)}</button> <span class="p47-undo-result"></span></td>`;
      const result = tr.querySelector('.p47-undo-result');
      tr.querySelector('.p47-undo-btn').addEventListener('click', () => runUndo([c.path], (o) => {
        result.textContent = undoResultText(c.path, o) || '';
      }));
      convertedBody.appendChild(tr);
    });
  }

  /** Runs one Convert or Undo with its bar, then its last line. */
  async function run(kind, call, onOutcome) {
    running = kind;
    refresh();
    showProgress(progressView(kind, null));
    const started = Date.now();
    try {
      const outcome = await call();
      onOutcome(outcome);
      status.textContent = summaryLine(kind, outcome, durationTextMs(Date.now() - started));
      const n = outcome.done.length;
      if (n > 0) showToast(kind === 'undo' ? P.undoneToast(n) : P.convertedToast(n), 'success');
      return outcome;
    } catch (err) {
      status.textContent = kind === 'undo' ? P.undoFailed(err) : P.failed(err);
      return null;
    } finally {
      running = null;
      progress.style.display = 'none';
      findBtn.disabled = !folderInput?.value?.trim();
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
    const showResults = (o) => rows.forEach((row, path) => {
      const text = convertResultText(path, o);
      if (text) row.result.textContent = text;
    });
    const outcome = await run('convert', () => convertProtocol47Demos(picked.map(pickOf)), showResults);
    // The converted demos leave the list and join Converted here; the
    // skipped ones stay, with their reasons.
    if (outcome?.done.length) {
      await relist();
      showResults(outcome);
    }
  });

  async function runUndo(paths, onOutcome) {
    const outcome = await run('undo', () => undoProtocol47Convert(paths), onOutcome);
    // The run's own line stays; the lists show where each demo is now.
    if (outcome?.done.length) await relist();
  }
  undoLastBtn.addEventListener('click', () => runUndo(null, () => {}));

  refreshUndoLast();
  return { refresh };
}
