// map_warnings.js
// Surfaces the one thing a demo cannot tell you by looking at it: whether the
// map it was recorded on is here, and whether it is the same build.
//
// Missing means the demo will not play. Wrong build means it will play, look
// approximately right, and every coordinate the tools take from that map will
// refer to a different world — which is the case worth a banner, because
// nothing else in the app would ever mention it.
//
// Grouped by map rather than by demo: twenty demos short of one map is one
// download, and a list of twenty rows saying the same thing is not a list.
//
// A demo recorded on an old build of its map plays right when Studio's map
// builds hold that build (#1547): it is no problem, and the note under the
// banner says which build it plays on. A problem row offers to add a build.

import { listen } from '@tauri-apps/api/event';
import { cancelMapDownload, checkDemoMaps, downloadMap } from './ipc_bridge.js';
import { downloadJobId, mapDownloadLine, showBytes, showSliding } from './download_progress.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';
import { escapeHtml } from './html.js';
import { createMapBuilds, startMapBuildWarnings } from './map_builds.js';
import { addLibraryUse, buildKey, buildText, fileName } from './map_builds_logic.js';
import { fetchWads, onWadsArrived } from './missing_wads.js';
import { downloadErrorText, isCancelledDownload } from './map_download_error.js';
import { focusBox, focusBoxWhenSpent, ignoreHeldPress } from './dialog_focus.js';

/** Problem key -> { mapName, expectedChecksum, state, demos: [names], detail,
 *  copyBeside }. */
let problems = new Map();
/** Build key -> { mapName, checksum, demos }: demos playing on a library build. */
let libraryUses = new Map();
/** The banner's map-build actions, once wired. */
let mapBuilds = null;

/** One problem per map AND wanted build: two demos of a map recorded on
 *  different builds are different questions, and a demo that is fine must not
 *  clear the warning for one that is not (#1539). */
function problemKey(row) {
  return buildKey(row.mapName, row.expectedChecksum);
}

/** The problems on the banner, for tests. */
export function listMapProblems() {
  return [...problems.values()];
}

/** The demos playing on a library build, for tests. */
export function listLibraryUses() {
  return [...libraryUses.values()];
}
let dismissed = false;
/** Problem key -> the demo paths its row listed when the user hid it with ×
 *  (#2065): a demo added since brings the row back. Forgotten with the queue. */
let dismissedKeys = new Map();
/** The row whose × was pressed last: only then the focus goes to its neighbour. */
let lastHidden = null;
let onChange = () => {};

/** The problems still to fix: not hidden by Dismiss or a row's ×, with the
 *  demos they are about (the Needs attention bar counts these, #2065). */
export function visibleMapProblems() {
  if (dismissed) return [];
  return [...problems]
    .filter(([key, p]) => !dismissedKeys.has(key) || p.demoPaths.some((path) => !dismissedKeys.get(key).has(path)))
    .map(([key, p]) => ({ ...p, key }));
}

/** Calls `fn` after every redraw of the maps list, with its rows changed or not. */
export function onMapProblemsChange(fn) {
  onChange = fn;
}
/** The banner's own downloads while they run (#1616): their job id, whether
 *  Cancel was pressed, and the abort for a WAD row's Get WADs. */
let bannerRun = null;

function bannerEl() {
  return document.querySelector('#map-warning-banner');
}

/**
 * Check every demo path against the map library and redraw the banner.
 *
 * Never throws: a map check that fails leaves the queue exactly as it was.
 */
export async function refreshMapWarnings(demoPaths, gamePath) {
  if (!gamePath || !Array.isArray(demoPaths) || demoPaths.length === 0) {
    render();
    return;
  }

  const changesBefore = queueChanges;
  const rows = await checkDemoMaps(demoPaths, gamePath);
  if (!Array.isArray(rows)) return;
  // The queue changed during the check: rows of demos it no longer holds
  // would put their maps back on the banner (#2007 review).
  const stillQueued = queueChanges === changesBefore ? null : queueNow;

  for (const row of rows) {
    if (stillQueued && !stillQueued.has(row.demoPath)) continue;
    if (row.mapName) syncWadProblem(row);
    if (row.mapName && row.state !== 'fromLibrary') libraryUses.delete(problemKey(row));
    // Plays right, on the build Studio puts in place (#1547).
    if (row.state === 'fromLibrary') {
      problems.delete(problemKey(row));
      addLibraryUse(libraryUses, row.mapName, row.expectedChecksum, row.demoName, row.demoPath);
      continue;
    }
    // `unverifiable` is a demo that states no build (an HLTV demo states it in
    // its server info since #1539, so this is a cut-short or unknown one). The
    // map is present; there is simply nothing to compare. Not a problem to report.
    if (row.state === 'ok' || row.state === 'unverifiable') {
      // A map that has since been fixed should stop being listed.
      if (row.mapName) problems.delete(problemKey(row));
      continue;
    }
    if (row.state === 'unreadableDemo') continue;

    const key = problemKey(row);
    const existing = problems.get(key);
    if (existing) {
      if (!existing.demos.includes(row.demoName)) existing.demos.push(row.demoName);
      if (!existing.demoPaths.includes(row.demoPath)) existing.demoPaths.push(row.demoPath);
      continue;
    }
    problems.set(key, {
      mapName: row.mapName,
      expectedChecksum: row.expectedChecksum ?? null,
      state: row.state,
      detail: row.detail,
      demos: [row.demoName],
      demoPaths: [row.demoPath],
      copyBeside: row.copyBeside ?? null,
      addonFile: row.addonFile ?? null,
    });
  }

  if (problems.size > 0) dismissed = false;
  render();
}

/** Takes WADs that just arrived off every missing-WAD row, dropping a row
 *  with none left. True when a row changed. */
export function dropArrivedWads(names) {
  const got = new Set(names.map((n) => n.toLowerCase()));
  let changed = false;
  for (const [key, problem] of problems) {
    if (problem.state !== 'missingWads') continue;
    const left = problem.wads.filter((w) => !got.has(w.toLowerCase()));
    if (left.length === problem.wads.length) continue;
    changed = true;
    if (left.length === 0) problems.delete(key);
    else problem.wads = left;
  }
  return changed;
}

/** A map missing WAD files is a problem of its own (#1592), beside any
 *  about the map itself: listed while the map check finds one missing,
 *  cleared once it finds none. */
function syncWadProblem(row) {
  const key = `${problemKey(row)}|wads`;
  const wads = Array.isArray(row.missingWads) ? row.missingWads : [];
  if (wads.length === 0) {
    problems.delete(key);
    return;
  }
  const existing = problems.get(key);
  if (existing) {
    existing.wads = wads;
    if (!existing.demos.includes(row.demoName)) existing.demos.push(row.demoName);
    if (!existing.demoPaths.includes(row.demoPath)) existing.demoPaths.push(row.demoPath);
    return;
  }
  problems.set(key, {
    mapName: row.mapName,
    expectedChecksum: row.expectedChecksum ?? null,
    state: 'missingWads',
    wads,
    demos: [row.demoName],
    demoPaths: [row.demoPath],
    copyBeside: null,
    addonFile: null,
  });
}

/** Bumped by each change to the queue's demos below, with the queue as it
 *  then was: a map check that ends after one takes no row for a demo that
 *  left meanwhile (#2007 review), since Rescan Recent Sessions' scans start
 *  checks they don't wait for before opening the next project. */
let queueChanges = 0;
let queueNow = new Set();

/** Keeps `entries` (problems or library uses, each with `demoPaths` and the
 *  file names in `demos`) to the demos in `queued`, dropping one left with
 *  none. True when one changed. */
function keepEntriesFor(entries, queued) {
  let changed = false;
  for (const [key, entry] of entries) {
    const paths = entry.demoPaths ?? [];
    const kept = paths.filter((path) => queued.has(path));
    if (kept.length === paths.length) continue;
    changed = true;
    if (kept.length === 0) {
      entries.delete(key);
      continue;
    }
    const keptNames = new Set(kept.map(fileName));
    entry.demoPaths = kept;
    entry.demos = entry.demos.filter((name) => keptNames.has(name));
  }
  return changed;
}

/** Keeps each problem, and each demo in the note under the banner, to the
 *  demos still in the queue (`demoPaths`), dropping one left with none: the
 *  banner is about the queue's demos, and a queue replaced in place (Rescan
 *  Recent Sessions opening one project after another, #2007) otherwise kept
 *  the maps of demos no longer in it. Matched by path, so a demo of the same
 *  file name in another folder keeps nothing. Redraws only when something
 *  went. An empty queue is resetMapWarnings's. */
export function keepMapWarningsFor(demoPaths) {
  const queued = new Set(demoPaths);
  queueChanges += 1;
  queueNow = queued;
  const changed = keepEntriesFor(problems, queued);
  if (keepEntriesFor(libraryUses, queued) || changed) render();
}

/** Moves `oldPath` to `newPath` in one entry's paths and names. */
function renameIn(entry, oldPath, newPath) {
  const paths = entry.demoPaths ?? [];
  const at = paths.indexOf(oldPath);
  if (at < 0) return false;
  if (paths.includes(newPath)) paths.splice(at, 1);
  else paths[at] = newPath;
  const oldName = fileName(oldPath);
  const newName = fileName(newPath);
  if (oldName !== newName) {
    if (!paths.some((path) => fileName(path) === oldName)) entry.demos = entry.demos.filter((name) => name !== oldName);
    if (!entry.demos.includes(newName)) entry.demos.push(newName);
  }
  return true;
}

/** A queued demo is at another path now (Find moved demos, an identical
 *  copy used in its place): its map is still what it was, so its rows follow
 *  it, as the queue's other per-path state does (#2007 review). */
export function renameMapWarningPath(oldPath, newPath) {
  if (oldPath === newPath) return;
  let changed = false;
  for (const entries of [problems, libraryUses]) {
    for (const entry of entries.values()) changed = renameIn(entry, oldPath, newPath) || changed;
  }
  for (const paths of dismissedKeys.values()) {
    if (paths.delete(oldPath)) paths.add(newPath);
  }
  if (queueNow.delete(oldPath)) queueNow.add(newPath);
  if (changed) render();
}

/** Forget everything — used when the queue is cleared. */
export function resetMapWarnings() {
  queueChanges += 1;
  queueNow = new Set();
  problems = new Map();
  libraryUses = new Map();
  dismissed = false;
  dismissedKeys = new Map();
  render();
}

/** The note under the banner: which demos play on a library build (#1547). */
function renderLibraryNote() {
  const note = document.querySelector('#map-builds-note');
  if (!note) return;
  note.hidden = libraryUses.size === 0;
  note.title = STRINGS.MAP_BUILDS.NOTE_HELP;
  note.innerHTML = [...libraryUses.values()]
    .map((use) => {
      const line = STRINGS.MAP_BUILDS.libraryNote(use.mapName, buildText(use.checksum), use.demos.length);
      return `<div class="map-builds-note-row">${escapeHtml(line)}</div>`;
    })
    .join('');
}

/** A problem row's map-build buttons: add a picked file, and use the copy
 *  found beside the map when there is one. */
function buildButtons(p) {
  const copy = p.copyBeside
    ? `<button class="map-use-copy-btn" data-key="${escapeHtml(p.key)}"
         title="${escapeHtml(STRINGS.MAP_BUILDS.useCopyTitle(p.copyBeside))}">
         ${escapeHtml(STRINGS.MAP_BUILDS.useCopyButton(fileName(p.copyBeside)))}
       </button>`
    : '';
  return `${copy}
    <button class="map-add-build-btn" data-key="${escapeHtml(p.key)}"
      title="${escapeHtml(STRINGS.MAP_BUILDS.ADD_BUTTON_TITLE)}">${STRINGS.MAP_BUILDS.ADD_BUTTON}</button>`;
}

/** A row's buttons: a map's builds and its download, or a map's WADs. */
function rowButtons(p) {
  if (p.state === 'missingWads') {
    return `<button class="map-download-btn" data-key="${escapeHtml(p.key)}"
      title="${escapeHtml(STRINGS.MAP_WADS.GET_BUTTON_TITLE)}">${STRINGS.MAP_WADS.GET_BUTTON}</button>`;
  }
  return `${buildButtons(p)}
    <button class="map-download-btn" data-key="${escapeHtml(p.key)}">
      ${STRINGS.MAPS.DOWNLOAD_BUTTON}
    </button>`;
}

/** The row's note that a file of the user's in dod_addon\maps is what the
 *  game plays, so Studio's builds can't help (#1547). */
function addonFileNote(p) {
  if (!p.addonFile) return '';
  return `<span class="map-addon-file" title="${escapeHtml(STRINGS.MAP_BUILDS.addonFileTitle(p.addonFile))}"
    style="opacity:.75">, ${escapeHtml(STRINGS.MAP_BUILDS.addonFileLabel)}</span>`;
}

function label(p) {
  const state = p.state;
  if (state === 'missingWads') return STRINGS.MAP_WADS.label(p.wads);
  if (state === 'missing') return STRINGS.MAPS.MISSING_LABEL;
  if (state === 'wrongBuild') return STRINGS.MAPS.WRONG_BUILD_LABEL;
  return STRINGS.MAPS.UNREADABLE_LABEL;
}

function render() {
  // While the banner's downloads run, a redraw (a scan ending, a WAD
  // arriving) would drop the step line and Cancel and enable the buttons
  // again; the click draws once its downloads end (#1639).
  // The bar's counts are not what #1639 protects: they stay live.
  if (bannerRun) {
    onChange();
    return;
  }
  renderLibraryNote();
  drawBanner();
  onChange();
}

/** The banner's button that has the focus, by what tells it from the others
 *  after a redraw, with its row's place; null when the focus is elsewhere. */
function focusedButton(el) {
  const active = document.activeElement;
  if (!active || !el.contains(active)) return null;
  const { id, className, dataset: { key } } = active;
  return { id, className, key, at: [...el.querySelectorAll('.map-row-dismiss')].findIndex((b) => b.dataset.key === key) };
}

/** Draws the banner again and keeps the focus on the same button, as the
 *  window's other rows do (queue_attention.js): a × just pressed leaves it to
 *  the next row's, any other button that is gone to the window's box. */
function drawBanner() {
  const el = bannerEl();
  if (!el) return;
  const had = focusedButton(el);
  drawBannerRows(el);
  if (!had) return;
  ignoreHeldPress();
  const same = [...el.querySelectorAll('button')]
    .find((b) => b.id === had.id && b.className === had.className && b.dataset.key === had.key);
  const pressed = had.className === 'map-row-dismiss' && had.key === lastHidden;
  const next = same ?? (pressed ? [...el.querySelectorAll('.map-row-dismiss')].slice(0, had.at + 1).at(-1) : null);
  if (next) next.focus({ preventScroll: !pressed });
  else focusBox(el.closest('.modal'));
}

function drawBannerRows(el) {
  const entries = visibleMapProblems();
  if (entries.length === 0) {
    el.hidden = true;
    el.innerHTML = '';
    return;
  }
  const demoCount = entries.reduce((n, p) => n + p.demos.length, 0);

  el.hidden = false;

  const rows = entries
    .map((p) => `
        <tr class="map-warning-row" data-map="${escapeHtml(p.mapName)}">
          <td class="map-name"><strong>${escapeHtml(p.mapName)}</strong></td>
          <td>${escapeHtml(label(p))}${addonFileNote(p)}</td>
          <td class="map-warning-demos" title="${escapeHtml(p.demos.join('\n'))}">${escapeHtml(STRINGS.MAPS.demoNames(p.demos))}</td>
          <td class="map-warning-actions">${rowButtons(p)}</td>
          <td class="queue-attention-x"><button class="map-row-dismiss" data-key="${escapeHtml(p.key)}" title="${escapeHtml(STRINGS.MAPS.ROW_DISMISS_TITLE)}">${STRINGS.MAPS.ROW_DISMISS}</button></td>
        </tr>`)
    .join('');

  // The same table look as the window's other sections (queue_attention.js).
  el.innerHTML = `
    <div style="display:flex; align-items:center; gap:8px; margin-bottom:6px;">
      <strong style="flex:1">${STRINGS.MAPS.BANNER_TITLE}</strong>
      <span style="opacity:.75">${STRINGS.MAPS.missingSummary(entries.length, demoCount)}</span>
      <button id="map-download-all-btn">${STRINGS.MAPS.DOWNLOAD_ALL_BUTTON}</button>
      <button id="map-dismiss-btn">${STRINGS.MAPS.DISMISS_BUTTON}</button>
    </div>
    <div class="table-wrapper queue-attention-table-wrap">
      <table class="queue-attention-table queue-attention-maps-table">
        <thead><tr>
          <th>${STRINGS.MAPS.COLUMN_MAP}</th><th>${STRINGS.MAPS.COLUMN_PROBLEM}</th>
          <th>${STRINGS.MAPS.COLUMN_DEMOS}</th><th>${STRINGS.MAPS.COLUMN_ACTION}</th><th></th>
        </tr></thead>
        <tbody>${rows}</tbody>
      </table>
    </div>`;
}

/** A problem row's Add a build… or Use <copy> click (#1547): adds the file to
 *  Studio's map builds, the banner disabled meanwhile, then checks the row's
 *  demos again: those it helps move from the problems to the note. */
async function addBuildFor(el, button, getGamePath) {
  const key = button.dataset.key;
  const problem = problems.get(key);
  if (!problem || !mapBuilds) return;
  let source = problem.copyBeside;
  if (button.classList.contains('map-add-build-btn')) {
    try {
      source = await mapBuilds.pickFile();
    } catch (err) {
      console.error('Error opening the map file dialog:', err);
      return;
    }
  }
  if (!source) return;

  el.querySelectorAll('button').forEach((b) => (b.disabled = true));
  focusBoxWhenSpent(el.closest('.modal'), button);
  button.textContent = STRINGS.MAP_BUILDS.ADDING;
  const added = await mapBuilds.add({
    mapName: problem.mapName,
    wanted: problem.expectedChecksum,
    source,
    statusEl: el,
  });
  if (added) {
    // What the map check says now, not what the add suggests: a file of the
    // user's in dod_addon\maps, say, still keeps the build out.
    await refreshMapWarnings(problem.demoPaths, getGamePath());
  }
  render();
}

/** Whether a problem row's download shows in the banner's own step line and
 *  bar: a map does, a WAD shows the bottom-left panel instead (#1617). */
export function usesBannerStatus(problem) {
  return problem?.state !== 'missingWads';
}

/**
 * Wire the banner's buttons once, at start-up.
 *
 * `getGamePath` is read at click time rather than captured, because the hl.exe
 * path can be set after a scan has already run.
 */
export function initMapWarnings(getGamePath, { mapBuildActions = null } = {}) {
  const el = bannerEl();
  if (!el) return;
  mapBuilds = mapBuildActions ?? createMapBuilds({ getGamePath });
  startMapBuildWarnings();
  // The map being downloaded, for the banner's step line and bar (#957).
  let active = null;

  // WADs got from the ask before a launch, or a toast, fix rows here too.
  onWadsArrived((names) => {
    if (dropArrivedWads(names)) render();
  });
  const showStep = (event) => {
    const line = el.querySelector('#map-download-line');
    const bar = el.querySelector('#map-download-bar');
    if (!active || !line || bannerRun?.cancelled) return;
    line.textContent = mapDownloadLine(active.map, active.index, active.count, event);
    if (event?.step === 'downloading' && event.total) showBytes(bar, event.downloaded, event.total);
    else showSliding(bar);
  };
  listen('map_download_progress', (event) => {
    if (active && event.payload?.map === active.map) showStep(event.payload);
  }).catch((err) => console.error('Failed to listen for map_download_progress:', err));

  el.addEventListener('click', async (event) => {
    const target = event.target;
    if (!(target instanceof HTMLElement)) return;

    if (target.id === 'map-download-cancel-btn') {
      const run = bannerRun;
      if (!run || run.cancelled) return;
      run.cancelled = true;
      target.disabled = true;
      // The line is hidden during a WAD step: the bottom-left panel says
      // Cancelling there, and this keeps the text right for a map step.
      const line = el.querySelector('#map-download-line');
      if (line) line.textContent = STRINGS.MAPS.CANCELLING_LINE;
      showSliding(el.querySelector('#map-download-bar'));
      run.wads.abort();
      cancelMapDownload(run.job);
      return;
    }

    if (target.classList.contains('map-row-dismiss')) {
      lastHidden = target.dataset.key;
      dismissedKeys.set(target.dataset.key, new Set(problems.get(target.dataset.key)?.demoPaths));
      render();
      return;
    }

    if (target.id === 'map-dismiss-btn') {
      dismissed = true;
      render();
      return;
    }

    if (target.classList.contains('map-add-build-btn') || target.classList.contains('map-use-copy-btn')) {
      await addBuildFor(el, target, getGamePath);
      return;
    }

    const wanted =
      target.id === 'map-download-all-btn'
        ? visibleMapProblems().map((p) => p.key)
        : target.classList.contains('map-download-btn')
          ? [target.dataset.key]
          : [];
    if (wanted.length === 0) return;

    const gamePath = getGamePath();
    if (!gamePath) {
      showToast(STRINGS.MAPS.NO_GAME_PATH, 'error');
      return;
    }

    // Disable the whole banner for the duration: two downloads of the same map
    // would race each other onto the same path.
    el.querySelectorAll('button').forEach((b) => (b.disabled = true));
    const previous = target.textContent;
    target.textContent = STRINGS.MAPS.DOWNLOADING;

    el.insertAdjacentHTML(
      'beforeend',
      `<div id="map-download-status" style="display:flex; align-items:center; gap:8px; margin-top:6px;">
        <span id="map-download-line" style="flex:1"></span>
        <progress id="map-download-bar" style="width:160px;"></progress>
        <button id="map-download-cancel-btn" type="button" style="margin-left:auto;">${STRINGS.MAPS.CANCEL_BUTTON}</button>
      </div>`
    );

    // The banner's own line and bar are for map downloads; a WAD has the
    // bottom-left panel's, so two bars never show for one download (#1617).
    // Cancel stays: it stops a WAD download too (#1616).
    const showStatus = (shown) => {
      for (const id of ['#map-download-line', '#map-download-bar']) {
        const part = el.querySelector(id);
        if (part) part.style.display = shown ? '' : 'none';
      }
    };

    // A map that just arrived may need WADs of its own: its demos are checked
    // again once the downloads end (#1594 review).
    const recheck = new Set();
    // One job for the whole click: a Cancel stops the map in hand and every
    // later one.
    // Kept in a local so this click's loop never reads another click's run.
    const run = { job: downloadJobId(), cancelled: false, wads: new AbortController() };
    bannerRun = run;
    const notInstalled = [];
    for (const [i, key] of wanted.entries()) {
      const problem = problems.get(key);
      if (!problem) continue;
      if (run.cancelled) {
        notInstalled.push(...(problem.state === 'missingWads' ? problem.wads : [problem.mapName]));
        continue;
      }
      showStatus(usesBannerStatus(problem));
      if (!usesBannerStatus(problem)) {
        const missing = await fetchWads(problem.wads, gamePath, { signal: run.wads.signal });
        if (missing.length === 0) problems.delete(key);
        onChange();
        continue;
      }
      const mapName = problem.mapName;
      active = { map: mapName, index: i + 1, count: wanted.length };
      showStep(null);
      try {
        const result = await downloadMap(mapName, problem.expectedChecksum, gamePath, run.job);
        problems.delete(key);
        onChange(); // the bar's count, while the banner itself waits for the run's end
        (problem.demoPaths || []).forEach((p) => recheck.add(p));
        showToast(
          result.alreadyCorrect
            ? STRINGS.MAPS.alreadyCorrectToast(mapName)
            : STRINGS.MAPS.installedToast(mapName),
          'success'
        );
        if (result.replacedPath) {
          showToast(STRINGS.MAPS.replacedNote(result.replacedPath), 'info');
        }
      } catch (err) {
        if (isCancelledDownload(err)) notInstalled.push(mapName);
        else showToast(STRINGS.MAPS.downloadFailedToast(mapName, downloadErrorText(err)), 'error');
      }
    }

    if (notInstalled.length) showToast(STRINGS.MAPS.cancelledToast(notInstalled), 'info');
    if (bannerRun === run) bannerRun = null;
    active = null;
    target.textContent = previous;
    render();
    if (recheck.size > 0) await refreshMapWarnings([...recheck], gamePath);
  });
}
