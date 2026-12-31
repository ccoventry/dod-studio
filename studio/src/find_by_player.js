// find_by_player.js: Find by Player (#2061), the window the Capture queue's
// + Find by Player button opens: a SteamID or name, the kinds of demo, the
// folders; a search with its progress and Cancel; the demos found, which of
// them the project holds, and Add to Project for the ticked ones. The search
// itself is native::player_search; the pure parts are find_by_player_logic.js.

import { listen } from '@tauri-apps/api/event';
import { findDemosByPlayer, cancelPlayerSearch, logFrontendEvent } from './ipc_bridge.js';
import { createPlainWindow } from './plain_window.js';
import { pickPath } from './pick_path.js';
import { showToast } from './toast.js';
import { clockLong, durationTextMs } from './time_format.js';
import { fileNameOf, pathKey, shownPath } from './path_display.js';
import { KINDS, playerQuery, defaultFolders, withoutNested, rowsFor, tickedAtStart, inProjectCell, progressView, summaryText, typeLabel, typeTitle, sameMatchCell, sameMatchCount } from './find_by_player_logic.js';
import { STRINGS } from './strings.js';

/**
 * Wires the button and its window. `getDemos()` is the queue (what the open
 * project holds), `getPinnedFolders()` the Pinned folders, and
 * `addDemos(paths)` adds demo files to the queue as + Add Demo Files does.
 */
export function startFindByPlayer({ getDemos, getPinnedFolders = () => [], addDemos }) {
  const $ = (sel) => document.querySelector(sel);
  const openBtn = $('#find-by-player-btn');
  const modal = $('#find-by-player-modal');
  if (!openBtn || !modal) return;
  const s = STRINGS.FIND_BY_PLAYER;

  const { open, close } = createPlainWindow(modal, $('#find-by-player-close-btn'));

  // Folders the user added or took out in this window, kept while Studio runs.
  const added = [];
  const removed = new Set();
  let folders = [];
  let running = false;
  let matches = [];
  let ticked = new Set();

  function currentFolders() {
    const all = withoutNested([...defaultFolders(getDemos(), getPinnedFolders()), ...added]);
    return all.filter((f) => !removed.has(pathKey(f)));
  }

  function renderFolders() {
    const list = $('#find-by-player-folders');
    list.replaceChildren();
    if (folders.length === 0) {
      const empty = document.createElement('li');
      empty.className = 'text-muted';
      empty.textContent = s.FOLDERS_EMPTY;
      list.append(empty);
    }
    for (const folder of folders) {
      const li = document.createElement('li');
      const path = document.createElement('span');
      path.textContent = shownPath(folder);
      path.title = shownPath(folder);
      const remove = document.createElement('button');
      remove.type = 'button';
      remove.className = 'find-by-player-remove';
      remove.textContent = '×';
      remove.title = s.REMOVE_FOLDER_TITLE;
      remove.disabled = running;
      remove.addEventListener('click', () => {
        removed.add(pathKey(folder));
        folders = folders.filter((f) => f !== folder);
        renderFolders();
      });
      li.append(remove, path);
      list.append(li);
    }
  }

  function cell(text, title) {
    const td = document.createElement('td');
    td.textContent = text;
    if (title) td.title = title;
    return td;
  }

  // An Other POV cell is focusable and named, so its recorder shows on focus too.
  function typeCell(row) {
    const title = typeTitle(row);
    const td = cell(typeLabel(row), title);
    if (title) {
      td.tabIndex = 0;
      td.setAttribute('aria-label', title);
    }
    return td;
  }

  function renderResults() {
    $('#find-by-player-table thead th').setAttribute('aria-label', s.TICK_HEADER_LABEL);
    const body = $('#find-by-player-body');
    const rows = rowsFor(matches, getDemos());
    body.replaceChildren();
    if (rows.length === 0) {
      const tr = document.createElement('tr');
      const td = cell(s.NO_RESULTS_ROW);
      td.colSpan = 8;
      td.className = 'table-empty';
      tr.append(td);
      body.append(tr);
    }
    for (const row of rows) {
      const tr = document.createElement('tr');
      const inProject = inProjectCell(row);
      const sameMatch = sameMatchCell(row);
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.className = 'find-by-player-row-cb';
      box.disabled = row.inProject || running;
      box.checked = !row.inProject && ticked.has(row.path);
      box.addEventListener('change', () => {
        if (box.checked) ticked.add(row.path);
        else ticked.delete(row.path);
        updateAddButton();
      });
      const tick = document.createElement('td');
      box.setAttribute('aria-label', s.tickRowLabel(fileNameOf(row.path)));
      tick.append(box);
      // The band is drawn on this first cell.
      if (sameMatch.bandTitle) tick.title = sameMatch.bandTitle;
      const copies = row.copies || [];
      const others = row.otherLengths || [];
      const lengthText = (secs) => (secs == null ? s.LENGTH_UNKNOWN : clockLong(secs));
      const file = cell(
        fileNameOf(row.path) + (copies.length ? s.copiesNote(copies.length) : '')
          + (others.length ? s.otherLengthsNote(others.length) : ''),
        [
          shownPath(row.path),
          ...(copies.length ? [s.copiesTitle(copies.map(shownPath))] : []),
          ...(others.length ? [s.otherLengthsTitle(others.map((o) => ({ length: lengthText(o.lengthSecs), path: shownPath(o.path) })))] : []),
        ].join('\n'));
      tr.append(
        tick,
        typeCell(row),
        cell(row.map, row.map),
        cell(lengthText(row.lengthSecs)),
        cell(row.playerName, row.playerName),
        file,
        cell(inProject.text, inProject.title),
        cell(sameMatch.text, sameMatch.title),
      );
      if (row.inProject || row.splitPieces || row.otherLengthHeld) tr.classList.add('find-by-player-held');
      if (sameMatch.band) tr.classList.add(sameMatch.band);
      body.append(tr);
    }
    $('#find-by-player-match-legend').hidden = sameMatchCount(rows) === 0;
    // Ticks only for rows still not in the project.
    ticked = new Set(rows.filter((r) => !r.inProject && ticked.has(r.path)).map((r) => r.path));
    updateAddButton();
  }

  function updateAddButton() {
    const add = $('#find-by-player-add-btn');
    add.textContent = s.addButton(ticked.size);
    add.disabled = running || ticked.size === 0;
    $('#find-by-player-select-new-btn').disabled = running || matches.length === 0;
  }

  function setRunning(on) {
    running = on;
    $('#find-by-player-search-btn').disabled = on;
    $('#find-by-player-cancel-btn').disabled = !on;
    $('#find-by-player-query').disabled = on;
    $('#find-by-player-add-folder-btn').disabled = on;
    modal.querySelectorAll('.find-by-player-kind, #find-by-player-cloud').forEach((b) => { b.disabled = on; });
    $('#find-by-player-progress').hidden = !on;
    renderFolders();
    updateAddButton();
  }

  function showProgress(view) {
    const bar = $('#find-by-player-progress');
    const fill = bar.querySelector('.progress-bar-fill');
    bar.classList.toggle('indeterminate', Boolean(view.indeterminate));
    fill.style.width = `${view.indeterminate ? 100 : view.pct}%`;
    $('#find-by-player-status').textContent = view.text;
  }

  listen('player_search_progress', (event) => {
    if (running) showProgress(progressView(event.payload || {}));
  });

  function request() {
    const query = playerQuery($('#find-by-player-query').value);
    if (!query) return { error: s.NEED_QUERY };
    const kinds = KINDS.filter((k) => modal.querySelector(`.find-by-player-kind[value="${k}"]`)?.checked);
    if (kinds.length === 0) return { error: s.NEED_KIND };
    if (folders.length === 0) return { error: s.NEED_FOLDER };
    return { folders, query, kinds, readCloudOnly: Boolean($('#find-by-player-cloud').checked) };
  }

  async function search() {
    const req = request();
    if (req.error) {
      $('#find-by-player-status').textContent = req.error;
      return;
    }
    matches = [];
    ticked = new Set();
    renderResults();
    setRunning(true);
    showProgress({ pct: 0, indeterminate: true, text: s.STARTING });
    const startedAt = Date.now();
    try {
      const outcome = await findDemosByPlayer(req);
      matches = outcome.matches || [];
      // The demos the project lacks start ticked: adding them is what the
      // search is for.
      const rows = rowsFor(matches, getDemos());
      ticked = tickedAtStart(rows);
      setRunning(false);
      renderResults();
      $('#find-by-player-status').textContent = summaryText(outcome, rows, durationTextMs(Date.now() - startedAt));
      // Closed mid-search: say it ended, since nothing else would.
      if (modal.style.display === 'none') {
        showToast(s.endedToast(matches.length, Boolean(outcome.cancelled)), 'info', 10000, {
          action: { label: s.OPEN_BUTTON, onClick: () => openBtn.click() },
        });
      }
    } catch (err) {
      setRunning(false);
      $('#find-by-player-status').textContent = s.failedLine(err);
      if (modal.style.display === 'none') {
        showToast(s.failedLine(err), 'error', 10000, {
          action: { label: s.OPEN_BUTTON, onClick: () => openBtn.click() },
        });
      }
    }
  }

  openBtn.addEventListener('click', () => {
    if (!running) {
      folders = currentFolders();
      renderFolders();
    }
    renderResults();
    // The box is greyed out, and takes no focus, while a search runs.
    open(running ? null : $('#find-by-player-query'), () => openBtn);
    const box = modal.querySelector('.modal-content');
    if (box) box.scrollTop = 0; // a low window kept its place while closed
  });
  $('#find-by-player-search-btn').addEventListener('click', search);
  $('#find-by-player-query').addEventListener('keydown', (e) => { if (e.key === 'Enter' && !running) search(); });
  $('#find-by-player-cancel-btn').addEventListener('click', async () => {
    $('#find-by-player-cancel-btn').disabled = true;
    $('#find-by-player-status').textContent = s.CANCELLING;
    await cancelPlayerSearch();
  });
  $('#find-by-player-add-folder-btn').addEventListener('click', async () => {
    try {
      const picked = await pickPath({ field: 'find_by_player.folder', directory: true, multiple: false, title: s.ADD_FOLDER_DIALOG_TITLE });
      const folder = Array.isArray(picked) ? picked[0] : picked;
      if (!folder) return;
      removed.delete(pathKey(folder));
      added.push(folder);
      folders = withoutNested([...folders, folder]);
      renderFolders();
    } catch (err) {
      console.error('Find by Player: could not open the folder picker:', err);
    }
  });
  $('#find-by-player-select-new-btn').addEventListener('click', () => {
    ticked = tickedAtStart(rowsFor(matches, getDemos()));
    renderResults();
  });
  $('#find-by-player-add-btn').addEventListener('click', () => {
    const paths = [...ticked];
    if (paths.length === 0) return;
    logFrontendEvent(s.addLog(paths.length));
    showToast(s.addedToast(paths.length), 'info');
    ticked = new Set();
    close();
    // The queue's own scan line shows the add; the rows are marked again
    // the next time the window opens.
    Promise.resolve(addDemos(paths)).catch((err) => console.error('Find by Player: adding demos failed:', err));
  });
}
