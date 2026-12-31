// repair_pane.js
// The Demo Auditor's Damaged Demos tab (#15): every demo in the Target Folder
// with a gap in it (the frames stop making sense partway), and a Repair for
// each one and for the ticked ones. A repair is saved next to the demo as
// <name>_repaired.dem (demo_repair_manager.rs); the original is never
// changed. A demo that recorded more than one map also gets Repair & Split
// (repair_split.js): a split can't read past the damage, so it is repaired
// first. Find shows a bar while it reads the demos; each repair shows its
// own bar and step line in its row, then what it came to, which
// repair_status.js remembers for the queue and Highlight Details (#1974).

import { listen } from '@tauri-apps/api/event';
import {
  findDamagedDemos, cancelDamagedScan, repairDemo, cancelDemoRepair, revealInExplorer, logFrontendEvent,
} from './ipc_bridge.js';
import { escapeHtml } from './html.js';
import { mapNames } from './several_maps.js';
import { STRINGS } from './strings.js';
import { setAuditorFooter } from './auditor_footer.js';
import { fileNameOf } from './path_display.js';
import { durationTextMs } from './time_format.js';
import { sizeText } from './analyzer_damage.js';
import { repairProgressBar, repairFailedText, repairResultText, repairGapsTitle, breaksAtCell } from './repair_view.js';
import { repairSplitDoneText, repairThenSplit } from './repair_split.js';
import { noteRepairFailed, noteRepairResult } from './repair_status.js';
import { beginOutsideRepair, demoJobOf, isRepairedOutside } from './queue_demo_jobs.js';
import { badStartSentence, emptySentence, unreadSentence, withSentences } from './unchecked_files.js';
import { setRepairTabBusy, isOtherPaneBusy, onRepairTabBusyChange } from './repair_tab_busy.js';

/** Wires the tab. Needs nothing from main.js: it reads the page's Target
 *  Folder and talks to the backend itself. */
export function createRepairPane() {
  const $ = (sel) => document.querySelector(sel);
  const folderInput = $('#audit-target-folder-input');
  const recursive = $('#repair-recursive');
  const findBtn = $('#repair-find-btn');
  const cancelBtn = $('#repair-cancel-btn');
  const checkedBtn = $('#repair-checked-btn');
  const selectAll = $('#repair-select-all');
  const status = $('#repair-status');
  const body = $('#repair-body');
  const progress = $('#repair-progress');
  if (!findBtn || !body) return null;

  const R = STRINGS.REPAIR;
  let scanning = false;
  let repairing = 0;
  // The listed demos and, per path, the row's widgets.
  let shown = [];
  const rows = new Map();
  // Each running repair's bar, by path, fed by `repair_progress`.
  const bars = new Map();
  // The demos a Repair & Split is running on (its bar is fed by repair_split.js).
  const splitting = new Set();
  let repairedCount = 0;
  // Set by Cancel during Repair Checked: the demo being repaired stops, and
  // none after it starts.
  let stopChecked = false;

  const updateFooter = () => setAuditorFooter('repair', R.footer(shown.length, repairedCount));
  updateFooter();
  // Find redraws the list, so it waits while a repair runs, and while the
  // protocol-47 pane, which shares it, still scans or converts (#1553).
  const refresh = () => {
    const mine = scanning || repairing > 0;
    setRepairTabBusy('damaged', mine);
    const other = isOtherPaneBusy('damaged');
    findBtn.disabled = !folderInput?.value?.trim() || mine || other;
    checkedBtn.disabled = mine || other || shown.length === 0;
  };
  folderInput?.addEventListener('input', refresh);
  onRepairTabBusyChange(refresh);
  refresh();

  const showProgress = (pct, text) => {
    progress.hidden = false;
    const fill = progress.querySelector('.progress-bar-fill');
    if (fill) fill.style.width = `${Math.round(pct)}%`;
    status.textContent = text;
  };

  listen('repair_scan_progress', (event) => {
    if (!scanning) return;
    const { done, total, demo } = event.payload || {};
    showProgress(total ? (done / total) * 100 : 0, R.scanning(done, total, demo));
  }).catch(() => {}); // a progress listener that fails to attach only leaves the bar still
  listen('repair_progress', (event) => {
    const bar = bars.get(event.payload?.path);
    bar?.update(event.payload.progress);
  }).catch(() => {}); // a progress listener that fails to attach only leaves the bar still

  findBtn.addEventListener('click', async () => {
    const folder = folderInput?.value?.trim();
    if (!folder) {
      status.textContent = R.CHOOSE_FOLDER_FIRST;
      return;
    }
    scanning = true;
    cancelBtn.disabled = false;
    body.innerHTML = '';
    rows.clear();
    shown = [];
    repairedCount = 0;
    updateFooter();
    refresh();
    showProgress(0, R.scanning(0, 0, ''));
    let cancelled = false;
    try {
      const { demos, empty, bad_start: badStart, unread } = await findDamagedDemos(folder, !!recursive?.checked);
      cancelled = cancelBtn.dataset.cancelled === '1';
      shown = demos;
      demos.forEach(addRow);
      const found = demos.length === 0 && unread.length > 0 ? R.NONE_AMONG_READ : R.found(demos.length);
      status.textContent = withSentences(cancelled ? R.cancelledFound(demos.length) : found,
        emptySentence(empty), badStartSentence(badStart), unreadSentence(unread));
    } catch (err) {
      status.textContent = R.scanFailed(err);
    } finally {
      scanning = false;
      delete cancelBtn.dataset.cancelled;
      cancelBtn.disabled = true;
      progress.hidden = true;
      updateFooter();
      refresh();
    }
  });

  cancelBtn.addEventListener('click', async () => {
    status.textContent = R.CANCELLING;
    cancelBtn.disabled = true;
    if (scanning) {
      cancelBtn.dataset.cancelled = '1';
      try { await cancelDamagedScan(); } catch { /* logged by ipc_bridge */ }
      return;
    }
    // A repair run: stop each one that is going, and Repair Checked's rest.
    stopChecked = true;
    for (const path of [...bars.keys(), ...splitting]) {
      try { await cancelDemoRepair(path); } catch { /* logged by ipc_bridge */ }
    }
  });

  selectAll?.addEventListener('change', () => {
    rows.forEach((r) => { r.tick.checked = selectAll.checked; });
  });

  checkedBtn.addEventListener('click', async () => {
    const picked = shown.filter((d) => rows.get(d.path)?.tick.checked);
    if (picked.length === 0) {
      status.textContent = R.NOTHING_TICKED;
      return;
    }
    const started = Date.now();
    logFrontendEvent(R.auditorRepairStartLog(picked.length));
    let done = 0;
    stopChecked = false;
    cancelBtn.disabled = false;
    for (const [i, d] of picked.entries()) {
      if (stopChecked) break;
      status.textContent = R.repairingN(i + 1, picked.length, fileNameOf(d.path));
      if (await repairRow(d)) done += 1;
    }
    cancelBtn.disabled = true;
    status.textContent = stopChecked ? R.repairedNCancelled(done, picked.length) : R.repairedN(done, picked.length);
    logFrontendEvent(R.auditorRepairDoneLog(done, picked.length, durationTextMs(Date.now() - started), stopChecked));
  });

  /// Adds `d`'s row: tick (off when a repair was saved before, as Split Maps
  /// starts a split map), name (with a chip for that repair), where it
  /// breaks, size, and its Repair button.
  function addRow(d) {
    const tr = document.createElement('tr');
    const name = fileNameOf(d.path);
    const maps = (d.maps || []).length > 1
      ? `<span class="split-demo-meta" title="${escapeHtml(mapNames(d.maps))}">${escapeHtml(R.mapsCount(d.maps.length))}</span> `
      : '';
    const before = d.repaired
      ? `<span class="split-done-chip" title="${escapeHtml(R.alreadyRepairedTitle(fileNameOf(d.repaired)))}">${escapeHtml(R.ALREADY_REPAIRED_CHIP)}</span>`
      : '';
    const breaks = breaksAtCell(d.first_hole, sizeText);
    tr.innerHTML = `
      <td><input type="checkbox" class="repair-tick"${d.repaired ? '' : ' checked'} /></td>
      <td><span class="repair-name" title="${escapeHtml(d.path)}">${escapeHtml(name)}</span> ${maps}${before}</td>
      <td title="${escapeHtml(breaks.title)}">${escapeHtml(breaks.text)}</td>
      <td>${escapeHtml(sizeText(d.size_bytes))}</td>
      <td class="repair-result-cell"><button type="button" class="repair-row-btn">${escapeHtml(R.REPAIR_BUTTON)}</button>${maps ? ` <button type="button" class="repair-split-btn" title="${escapeHtml(R.REPAIR_SPLIT_TITLE)}">${escapeHtml(R.REPAIR_SPLIT_BUTTON)}</button>` : ''}<span class="repair-result"></span></td>`;
    const row = {
      tick: tr.querySelector('.repair-tick'),
      button: tr.querySelector('.repair-row-btn'),
      splitButton: tr.querySelector('.repair-split-btn'),
      cell: tr.querySelector('.repair-result-cell'),
      result: tr.querySelector('.repair-result'),
    };
    row.button.addEventListener('click', async () => {
      cancelBtn.disabled = false;
      await repairRow(d);
      cancelBtn.disabled = bars.size === 0;
    });
    row.splitButton?.addEventListener('click', async () => {
      cancelBtn.disabled = false;
      await repairSplitRow(d);
      cancelBtn.disabled = bars.size === 0 && splitting.size === 0;
    });
    rows.set(d.path, row);
    body.appendChild(tr);
  }

  /// Repairs one listed demo, its bar in its row while it runs and the
  /// outcome there after. Resolves whether a repair was saved.
  async function repairRow(d) {
    const row = rows.get(d.path);
    // One job per demo: Repair Checked reaching a row whose own Repair or
    // Repair & Split is still going would write a second repair of it.
    if (!row || busy(d.path) || queueBusy(d.path, row)) return false;
    repairing += 1;
    refresh();
    row.button.disabled = true;
    if (row.splitButton) row.splitButton.disabled = true;
    row.result.textContent = '';
    const bar = repairProgressBar();
    bars.set(d.path, bar);
    row.cell.appendChild(bar.el);
    try {
      const result = await repairDemo(d.path);
      // What it came to is Highlight Details' and the queue's too (#1974).
      noteRepairResult(d.path, result);
      showResult(row, result);
      if (result.verdict === 'repaired') {
        // So Repair Checked, pressed again after a Cancel, repairs the rest.
        row.tick.checked = false;
        repairedCount += 1;
        updateFooter();
        return true;
      }
      return false;
    } catch (err) {
      noteRepairFailed(d.path, err);
      row.result.textContent = repairFailedText(err);
      return false;
    } finally {
      bar.el.remove();
      bars.delete(d.path);
      row.button.disabled = false;
      if (row.splitButton) row.splitButton.disabled = false;
      repairing -= 1;
      refresh();
    }
  }

  /// Repair & Split on one listed demo: one bar through both steps, then
  /// what it came to. Resolves whether it saved the repair.
  async function repairSplitRow(d) {
    const row = rows.get(d.path);
    if (!row || busy(d.path) || queueBusy(d.path, row)) return false;
    repairing += 1;
    refresh();
    row.button.disabled = true;
    row.splitButton.disabled = true;
    row.result.textContent = '';
    const bar = repairProgressBar();
    row.cell.appendChild(bar.el);
    splitting.add(d.path);
    const endRepair = beginOutsideRepair(d.path);
    try {
      const { result, written, already, cutShort, leftOut } = await repairThenSplit(d.path, bar.update);
      showResult(row, result);
      if (written) {
        row.result.textContent = repairSplitDoneText(result, written, leftOut, already, cutShort);
        row.tick.checked = false;
        repairedCount += 1;
        updateFooter();
      }
      return result.verdict === 'repaired';
    } catch (err) {
      row.result.textContent = repairFailedText(err, R.repairSplitFailed);
      return false;
    } finally {
      endRepair();
      bar.el.remove();
      splitting.delete(d.path);
      row.button.disabled = false;
      row.splitButton.disabled = false;
      repairing -= 1;
      refresh();
    }
  }

  /** Whether a repair (alone or with its split) of the demo at `path` runs. */
  function busy(path) {
    return bars.has(path) || splitting.has(path);
  }

  /** Whether the queue repairs or splits the demo at `path`, the scan of what
   *  that saved included, or the Demo Analyzer does; its row then says so.
   *  Another repair would write a second copy of it (#1735). */
  function queueBusy(path, row) {
    if (demoJobOf({ path }) !== null) row.result.textContent = R.QUEUE_BUSY;
    else if (isRepairedOutside({ path })) row.result.textContent = R.ALREADY_RUNNING;
    else return false;
    return true;
  }

  function showResult(row, result) {
    row.result.textContent = repairResultText(result);
    row.result.title = repairGapsTitle(result);
    if (result.written) {
      const show = document.createElement('button');
      show.type = 'button';
      show.className = 'repair-show-btn';
      show.textContent = R.SHOW_IN_FOLDER;
      show.addEventListener('click', () => revealInExplorer(result.written).catch(() => {})); // revealInExplorer already toasts and logs the failure
      row.result.append(' ', show);
    }
  }

  return { refresh };
}
