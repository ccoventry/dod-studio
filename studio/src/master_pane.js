// master_pane.js
// Renders the Master Demo Queue table with live per-demo status columns,
// selected-streak yield counts, and a functional delete action (M1-M4 parity).

import { NO_SAME_HIGHLIGHTS } from './queue_same_highlights.js';
import { isDemoTracked, isRangeModified } from './take_index.js';
import { logFrontendEvent, indexDemoPlayers } from './ipc_bridge.js';
import { listen } from '@tauri-apps/api/event';
import { SAME_KEY_PRESS_MS } from './context_menu.js';
import { groupPlayers } from './player_filter.js';
import { isAnyDialogOpen, themedConfirm } from './themed_confirm.js';
import { isPageCovered } from './nav.js';
import { TRASH_ICON_SVG } from './list_editor.js';
import { STRINGS } from './strings.js';
import { overLimitBadge } from './packet_entity_limit.js';
import { noCameraDataBadge } from './camera_data.js';
import { multiMapHint } from './queue_multimap.js';
import { damagedRepairHint, stalledRepairHint } from './queue_repair_hint.js';
import { listedStreaks, matchesQuickFilters, KILLS_FILTER } from './queue_filters.js';
import { renderQueueTotals } from './queue_totals.js';
import { matchesInQueue } from './queue_match_groups.js';
import { groupDemos, currentGroupBy } from './queue_group_by.js';
import { sortDemos, currentSortBy } from './queue_sort_by.js';
import { makeClearable } from './clearable_input.js';
import { HIGHLIGHT_STATUS, ZERO_COUNT_COLOR } from './status_colors.js';
import { countsCell, statusCounts, reviewCounts, initCountLegends } from './queue_counts.js';
import { arrangeQueueRows, demosInRowOrder } from './demo_groups_logic.js';
import { groupRow, checkState } from './queue_group_row.js';
import { headingRow, syncHeadingChecks } from './queue_heading.js';
import { createQueueRowTicks } from './queue_row_ticks.js';
import { partNeedsALook } from './queue_part_warning.js';
import { trackedBadge } from './queue_tracked_badge.js';
import { refuseBusyDemos } from './queue_demo_jobs.js';
import { highlightsSetAside } from './set_aside.js';

/** Which of the "tracked" reasons (take_index.js's isDemoTracked) apply
 *  anywhere in this demo, for the tracked badge's tooltip (and demo_card.js's). Must stay in sync with isDemoTracked's own checks. */
export function describeTrackedReasons(demo) {
  const streaks = demo?.streaks || [];
  let hasStatus = false, hasNotes = false, hasClipName = false, hasReview = false, hasRange = false;
  streaks.forEach(s => {
    if (s.status === HIGHLIGHT_STATUS.PENDING || s.status === HIGHLIGHT_STATUS.CAPTURED || s.status === HIGHLIGHT_STATUS.RENDERED) hasStatus = true;
    if (s.notes && s.notes.trim()) hasNotes = true;
    if (s.clipName && s.clipName.trim()) hasClipName = true;
    if (s.curation) hasReview = true;
    if (isRangeModified(s)) hasRange = true;
  });
  const reasons = [];
  if (hasStatus) reasons.push(STRINGS.WORKSPACE.REASON_STATUS);
  if (hasNotes) reasons.push(STRINGS.WORKSPACE.REASON_NOTE);
  if (hasClipName) reasons.push(STRINGS.WORKSPACE.REASON_CLIP_NAME);
  if (hasReview) reasons.push(STRINGS.WORKSPACE.REASON_REVIEW);
  if (hasRange) reasons.push(STRINGS.WORKSPACE.REASON_RANGE);
  if (highlightsSetAside(demo).length > 0) reasons.push(STRINGS.WORKSPACE.reasonSetAside(highlightsSetAside(demo).length));
  return reasons;
}

let currentDemos = [];
let currentOnSelectDemo = null;
let currentOnDeleteDemo = null;
// Tracks whether the queue was already empty on the last render, so the
// "queue just became empty" notification to currentOnSelectDemo only fires
// once per transition — see renderMasterList's empty-queue branch.
let wasEmptyQueue = false;
// main.js-owned async confirmation for deleting a *tracked* demo via the
// row's 🗑 button — opens the same Clear Selected/All modal (with its
// Save-First option) rather than a lesser plain confirm() just because it's
// one row. Resolves true/false; undefined here only if main.js never wires
// it, in which case the delete handler falls back to a plain confirm().
let currentOnRequestTrackedDeleteConfirm = null;
// main.js's handler for a missing demo's Locate button (#21).
let currentOnLocateDemo = null;
// main.js's handler for a missing demo's Use found copy button (#21).
let currentOnUseFoundCopy = null;
// main.js's handler for a multi-map demo's Split button (#217).
let currentOnSplitDemo = null;
// main.js's handler for Add its maps beside a queued demo's "Already split" (#1735).
let currentOnAddPieces = null;
// main.js's handlers for a damaged demo's Repair and Repair & Split (#15).
let currentRepairHandlers = null;
// demo_context_menu.js's handler for a row's right-click / Menu key (#1111).
let currentOnRowMenu = null;
let lastMenuKeyAt = -Infinity;
let currentSearchTerm = '';
// #174: the player picked in the header's player filter ('' = everyone), and
// the recorders looked up for demos scanned before a scan stored one
// (path -> { id, name } | null), filled in by `demo_players` events.
let currentPlayerId = '';
const lookedUpRecorders = new Map();
let recorderLookupRequest = 0;
let recorderLookupKey = '';
let playerOptionsKey = '';
// #54: the header's quick filters; #127 adds Tracked only. `keepPath` is the
// demo last opened in Highlight Details, which Tracked only keeps listed.
const quickFilters = { kills: KILLS_FILTER.ALL, ownerOnly: false, trackedOnly: false, keepPath: null };
// Row checkboxes for Clear Selected (Phase 4) — keyed by demo.path rather
// than array index, since delete-from-queue splices currentDemos and would
// otherwise leave an index-based selection pointing at the wrong rows.
const checkedPaths = new Set();
// Shift-click ranges, heading and group boxes (#2064, #2063): queue_row_ticks.js.
// `shownDemos` is the last draw's filtered list, for the Select All box.
let shownDemos = [];
const ticks = createQueueRowTicks({
  checkedPaths,
  afterChange: () => {
    syncSelectAllCheckboxState(shownDemos);
    syncHeadingChecks(document.querySelector('#master-demo-table-body'), (p) => checkedPaths.has(p));
    syncClearSelectedButtonState();
  },
});

/** The row to keep highlighted across a redraw this pane starts: the demo
 *  last opened (a click on a row or a group row sets it). */
function openedDemoIdx() {
  const i = currentDemos.findIndex((d) => d.path === quickFilters.keepPath);
  return i === -1 ? null : i;
}

/** Registers what a row's context menu opens (demo_context_menu.js). Called
 *  with `{ demo, row, select, at, fromKeyboard }`. */
export function setDemoRowMenuHandler(handler) {
  currentOnRowMenu = handler;
}

/** Selects `demo` as a left click on its row would. A queue re-render while
 *  the menu was open leaves `tr` detached with an index that may no longer be
 *  the demo's, so the index is looked up again. False when the demo is gone. */
function selectForMenu(demo, tr) {
  const idx = currentDemos.indexOf(demo);
  if (idx === -1) return false;
  if (tr.isConnected) tr.click();
  else if (currentOnSelectDemo) currentOnSelectDemo(demo, idx);
  return true;
}

/** Opens the row's menu at the pointer, or for the keyboard beside the row. */
function openRowMenu(demo, tr, e, fromKeyboard) {
  if (!currentOnRowMenu) return;
  let at = { x: e.clientX, y: e.clientY };
  if (fromKeyboard) {
    const box = tr.getBoundingClientRect();
    at = { x: box.left + 32, y: box.bottom };
  }
  currentOnRowMenu({ demo, row: tr, select: () => selectForMenu(demo, tr), at, fromKeyboard });
}

/** Who recorded `demo` ({ id, name }), or null: HLTV, no resolvable owner,
 *  or an older demo whose lookup hasn't come back yet. */
function recorderOf(demo) {
  if (demo.recorder_id) return { id: demo.recorder_id, name: demo.recorder_name || '' };
  return lookedUpRecorders.get(demo.path) || null;
}

/** Demos from a project saved before scans stored the recorder, which the
 *  player index can still answer for. A null recorder_id is a scan that
 *  found none (HLTV), so it isn't asked again. */
function needsRecorderLookup(demo) {
  return demo.recorder_id === undefined
    && demo.local_player_index !== null && demo.local_player_index !== undefined
    && !lookedUpRecorders.has(demo.path);
}

/** Asks for every demo still missing its recorder. A newer request replaces
 *  an older one in the queue's lane, so each one covers all of them. */
function lookUpMissingRecorders() {
  const paths = currentDemos.filter(needsRecorderLookup).map((d) => d.path);
  const key = paths.join('\n');
  if (!paths.length || key === recorderLookupKey) return;
  recorderLookupKey = key;
  recorderLookupRequest += 1;
  indexDemoPlayers(paths, recorderLookupRequest, 'queue');
}

listen('demo_players', (event) => {
  const p = event.payload || {};
  if (p.lane !== 'queue') return;
  const recorder = (p.players || []).find((pl) => pl.recorder);
  lookedUpRecorders.set(p.path, recorder ? { id: recorder.id, name: recorder.name } : null);
  if (recorder) renderMasterList(currentDemos, openedDemoIdx(), currentOnSelectDemo);
}).catch((err) => console.error('Failed to register demo_players listener:', err));

/** Every player who recorded a demo in the queue, one entry per id with
 *  every name it was seen with (player_filter.js's groupPlayers). */
export function getQueueRecorders() {
  return groupPlayers(currentDemos.map(recorderOf).filter(Boolean));
}

/** Who recorded `demo` (`{ id, name }`), from the scan or a lookup; null for
 *  an HLTV demo or one not looked up yet. */
export function queueRecorderOf(demo) {
  return recorderOf(demo);
}

/** Refills the player filter from the queue's recorders, keeping the pick
 *  while that player still has a demo in the queue. */
function renderPlayerFilterOptions() {
  const select = document.querySelector('#master-player-filter');
  if (!select) return;
  const options = groupPlayers(currentDemos.map(recorderOf).filter(Boolean));
  if (currentPlayerId && !options.some((o) => o.id === currentPlayerId)) currentPlayerId = '';
  // Rebuilt only when the list changed, so a re-render doesn't close the
  // dropdown under the user.
  const key = options.map((o) => `${o.id}\t${o.label}`).join('\n');
  if (key === playerOptionsKey && select.options.length) {
    select.value = currentPlayerId;
    return;
  }
  playerOptionsKey = key;
  const all = document.createElement('option');
  all.value = '';
  all.textContent = STRINGS.WORKSPACE.PLAYER_FILTER_ALL;
  select.replaceChildren(all, ...options.map((o) => {
    const opt = document.createElement('option');
    opt.value = o.id;
    opt.textContent = o.label;
    return opt;
  }));
  select.value = currentPlayerId;
}

function matchesPlayer(demo) {
  if (!currentPlayerId) return true;
  return recorderOf(demo)?.id === currentPlayerId;
}

/** Single source of truth for what the search box currently matches — used
 *  by rendering, the select-all header checkbox, and (via getVisibleDemos,
 *  exported for main.js) every bulk Clear action, so they can't drift apart
 *  on what "visible" means. */
function matchesSearch(demo, term) {
  if (!term) return true;
  return (demo.name && demo.name.toLowerCase().includes(term)) ||
    (demo.path && demo.path.toLowerCase().includes(term)) ||
    (demo.map_name && demo.map_name.toLowerCase().includes(term));
}

/** The demos currently visible under the active search filter (or every
 *  scanned demo, with no filter). Bulk Clear actions (main.js) scope to
 *  this rather than the full queue, matching the select-all checkbox's
 *  existing scoping — a search filter should narrow what a bulk action
 *  touches, not just what's on screen. */
export function getVisibleDemos() {
  return currentDemos.filter((d) => matchesSearch(d, currentSearchTerm) && matchesPlayer(d) && matchesQuickFilters(d, quickFilters));
}

/** Sets what Add its maps beside a queued demo's "Already split" runs
 *  (#1735): `(demo, files)`, queue_split.js's addSplitPieces. */
export function setAddPiecesHandler(handler) {
  currentOnAddPieces = handler;
}

/** `demos` as the queue draws them: sorted, under Group by's header lines (#685,
 *  #823), a demo group one row, its parts under it while it is open (#1646). */
function queueRows(demos) {
  const sortedDemos = sortDemos(demos, currentSortBy(), { recorderOf });
  const groups = groupDemos(sortedDemos, currentGroupBy(), { matches: matchesInQueue(), recorderOf });
  const rows = groups
    ? groups.flatMap((g) => [{ header: g }, ...g.demos.map((demo) => ({ demo }))])
    : sortedDemos.map((demo) => ({ demo }));
  return arrangeQueueRows(rows, currentGroups.viewOf, currentGroups.isExpanded);
}

const pathsInRowOrder = (demos, options) => demosInRowOrder(queueRows(demos), options).map((d) => d.path);

/** The paths of the visible demos (getVisibleDemos), from the top row down. */
export function getShownPaths() {
  return pathsInRowOrder(getVisibleDemos());
}

/** `paths` in the queue's order: the visible demos from the top row down, a demo
 *  group's hidden parts with it, then the others the filters hide, sorted alike. */
export function inQueueOrder(paths) {
  const visible = new Set(getVisibleDemos());
  const wanted = new Set(paths);
  return [...new Set([...pathsInRowOrder([...visible], { hiddenParts: true }), ...pathsInRowOrder(currentDemos.filter((d) => !visible.has(d)))])].filter((p) => wanted.has(p));
}

/** Sets what a damaged demo's buttons run (#15): `{ repair, repairSplit }`,
 *  each `(demo, update)`, from queue_repair.js. */
export function setRepairDemoHandlers(handlers) {
  currentRepairHandlers = handlers;
}

// queue_same_highlights.js's lookups (#1584): a repeat Review never plays
// isn't counted unmarked, and a mark shown from another copy counts as one.
let currentSame = NO_SAME_HIGHLIGHTS;

/** Sets the lookups for the highlights another copy of their recording holds. */
export function setSameHighlights(sameHighlights) {
  currentSame = sameHighlights;
}

// missing_demos.js's line above the table, drawn with the queue, and the
// Look again button of a missing row (#1964).
let currentMissingDemos = { draw: () => {}, lookAgainButton: () => null };

/** Sets what shows the queue's missing demos: `draw(demos)` and
 *  `lookAgainButton(demo)`, an element or null. */
export function setMissingDemosView(view) {
  currentMissingDemos = view;
}

// queue_attention.js's panel above the table, drawn with the queue (#2065).
let currentAttentionView = { draw: () => {} };

/** Sets what draws the needs-attention panel: `draw(demos)`. */
export function setQueueAttentionView(view) {
  currentAttentionView = view;
}

/** What a queue row's Split and Repair buttons run, for the panel's rows
 *  (#2065): `{ split(demo, update), repair }`, the repair's own pair or null. */
export function getRowActionHandlers() {
  return { split: currentOnSplitDemo, repair: currentRepairHandlers };
}

/** A queued demo is at another path now: its row keeps its tick, who recorded
 *  it and its place under Tracked only, which are all kept by path. */
export function renameDemoPath(oldPath, newPath) {
  if (checkedPaths.delete(oldPath)) checkedPaths.add(newPath);
  if (lookedUpRecorders.has(oldPath)) {
    lookedUpRecorders.set(newPath, lookedUpRecorders.get(oldPath));
    if (newPath !== oldPath) lookedUpRecorders.delete(oldPath);
  }
  if (quickFilters.keepPath === oldPath) quickFilters.keepPath = newPath;
}

// demo_groups.js's "Part n/N" badge for a demo kept in a group (#1646).
let currentGroupBadge = () => null;
// demo_groups.js's groups, shown as one row each (#1646 part 2):
// `viewOf(demo)` the group's view (demo_groups_logic.js's groupView) or
// null, `isExpanded(view)` and `toggle(view)` for its ▸ / ▾, and
// `openMenu(view, { at, row, fromKeyboard })` for its right-click menu.
let currentGroups = { viewOf: () => null, isExpanded: () => false, toggle: () => {}, openMenu: () => {}, ungroup: () => {} };

/**
 * A demo group's row (queue_group_row.js) wired to the queue: a click
 * selects its first part, the checkbox ticks every part, and it stands for
 * the selected demo only while folded (open, the selected part's own row
 * does, so the arrow keys step through the parts).
 */
function groupQueueRow(view, shown, selectedDemoIdx, tableBody) {
  const expanded = currentGroups.isExpanded(view);
  const first = view.parts[0];
  const tr = groupRow(view, {
    shown,
    same: currentSame,
    selected: !expanded && view.parts.some((d) => currentDemos.indexOf(d) === selectedDemoIdx),
    expanded,
    // Parts with a warning of their own (missing, damaged, too many
    // entities...) are flagged on the folded row.
    attention: view.parts.filter((d) => partNeedsALook(d)).length,
    checked: checkState(view.parts, (d) => checkedPaths.has(d.path)),
    onSelect: () => {
      tableBody.querySelectorAll('tr').forEach((r) => r.classList.remove('table-row-selected'));
      quickFilters.keepPath = first.path;
      if (expanded) {
        renderMasterList(currentDemos, currentDemos.indexOf(first));
      } else {
        tr.classList.add('table-row-selected');
      }
      if (currentOnSelectDemo) currentOnSelectDemo(first, currentDemos.indexOf(first));
    },
    onToggle: () => {
      currentGroups.toggle(view);
      renderMasterList(currentDemos, openedDemoIdx());
    },
    onCheck: (ticked) => {
      ticks.tickGroup(view.parts.map((d) => d.path), ticked);
    },
    onUngroup: () => currentGroups.ungroup(view),
    onMenu: (e, fromKeyboard) => {
      const box = tr.getBoundingClientRect();
      const at = fromKeyboard ? { x: box.left + 32, y: box.bottom } : { x: e.clientX, y: e.clientY };
      currentGroups.openMenu(view, { at, row: tr, fromKeyboard });
    },
  });
  ticks.addGroup(tr.querySelector('.demo-group-cb'), view.parts);
  currentLook?.groupRow(tr, { view, shown, same: currentSame });
  return tr;
}

/** Sets how the queue folds demo groups into one row each (demo_groups.js). */
export function setQueueGroups(groups) {
  currentGroups = groups;
}

// The new look's Demos page (demos_page.js), or null for today's table:
// `demoRow(tr, { demo, part, same })` and `groupRow(tr, { view, shown, same })`
// make a finished row its card, and `changed({ same })` hears of every draw
// and every change of the ticks, before the rows are drawn.
let currentLook = null;

/** Sets the look of the queue's rows and draws them again; an empty queue has none. */
export function setQueueLook(look) {
  currentLook = look;
  if (currentDemos.length) renderMasterList(currentDemos, openedDemoIdx());
}

/** Sets the kills filter: a KILLS_FILTER value, or a list that must all pass. */
export function setKillsFilter(kills) {
  quickFilters.kills = kills;
  renderMasterList(currentDemos, openedDemoIdx(), currentOnSelectDemo);
}

/** Sets what draws a row's demo-group badge: `(demo) => element | null`. */
export function setDemoGroupBadge(badge) {
  currentGroupBadge = badge;
}

export function initMasterPane(onDeleteDemo, onRequestTrackedDeleteConfirm, onLocateDemo, onUseFoundCopy, onSplitDemo) {
  initCountLegends();
  if (onDeleteDemo) {
    currentOnDeleteDemo = onDeleteDemo;
  }
  if (onSplitDemo) {
    currentOnSplitDemo = onSplitDemo;
  }
  if (onLocateDemo) {
    currentOnLocateDemo = onLocateDemo;
  }
  if (onUseFoundCopy) {
    currentOnUseFoundCopy = onUseFoundCopy;
  }
  if (onRequestTrackedDeleteConfirm) {
    currentOnRequestTrackedDeleteConfirm = onRequestTrackedDeleteConfirm;
  }

  const searchInput =
    document.querySelector('#demo-search-input') ||
    document.querySelector('#demo-search-filter');

  if (searchInput) {
    searchInput.addEventListener('input', (e) => {
      currentSearchTerm = (e.target.value || '').toLowerCase().trim();
      renderMasterList(currentDemos, openedDemoIdx(), currentOnSelectDemo);
    });
    makeClearable(searchInput, STRINGS.WORKSPACE.SEARCH_CLEAR_TITLE);
  }

  document.querySelector('#master-player-filter')?.addEventListener('change', (e) => {
    currentPlayerId = e.target.value || '';
    renderMasterList(currentDemos, openedDemoIdx(), currentOnSelectDemo);
  });
  document.querySelector('#master-kills-filter')?.addEventListener('change', (e) => {
    setKillsFilter(e.target.value || KILLS_FILTER.ALL);
  });
  document.querySelector('#master-owner-only-cb')?.addEventListener('change', (e) => {
    quickFilters.ownerOnly = e.target.checked;
    renderMasterList(currentDemos, openedDemoIdx(), currentOnSelectDemo);
  });
  document.querySelector('#master-tracked-only-cb')?.addEventListener('change', (e) => {
    quickFilters.trackedOnly = e.target.checked;
    renderMasterList(currentDemos, openedDemoIdx(), currentOnSelectDemo);
  });

  const selectAllCb = document.querySelector('#master-select-all-cb');
  if (selectAllCb) {
    selectAllCb.addEventListener('change', (e) => {
      // Header checkbox only ever acts on the currently visible (filtered)
      // rows — checking it with an active search shouldn't silently select
      // demos that are hidden right now.
      const visiblePaths = getVisibleDemos().map(d => d.path);
      ticks.tickPaths(visiblePaths, e.target.checked);
      ticks.forgetAnchor();
    });
  }

  window.addEventListener('keydown', (e) => {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    const activeTab = document.querySelector('.nav-tab-btn.active')?.dataset.nav;
    if (activeTab !== 'workspace' || isAnyDialogOpen() || isPageCovered()) return;
    // An open menu, a dropdown, a note or a number box keeps its arrows, as does any field
    // of Configuration or Render.
    if (e.target?.closest?.('.context-menu, select, textarea, input[type="number"], :is(#export-config-panel, #render-studio-panel) input')) return;

    // The arrows step over what is no demo of its own: a header line (#685, #823), and
    // the row of an open group, whose click opens its first part, listed under it.
    const rows = Array.from(document.querySelectorAll('#master-demo-table-body tr:not(.queue-match-header, .queue-group-open)'));
    if (!rows.length || rows[0].querySelector('.table-empty')) return;

    // Instant select, no separate cursor: selecting a row here just wires up
    // currentOnSelectDemo from an already-in-memory `demo` object (no IPC),
    // so there's no cost to gate behind a commit step. #99.
    const currentIndex = rows.findIndex(r => r.classList.contains('table-row-selected'));
    const dir = e.key === 'ArrowDown' ? 1 : -1;
    const newIndex = currentIndex === -1 ? 0 : Math.min(rows.length - 1, Math.max(0, currentIndex + dir));
    if (newIndex === currentIndex) return;

    e.preventDefault();
    rows[newIndex].click();
    // The click draws the list again, so the row to bring into view is a new one.
    document.querySelector('#master-demo-table-body .table-row-selected')?.scrollIntoView({ block: 'nearest' });
  });
}

// ── Status helpers ────────────────────────────────────────────────────────────

// listedStreaks lives in queue_filters.js, beside the quick
// filters that share it; re-exported for main.js and detail callers.
export { listedStreaks };

// ── Row selection (Clear Selected) ──────────────────────────────────────────

/** Demo paths currently checked in the Master Queue, for Clear Selected. */
export function getCheckedDemoPaths() {
  return Array.from(checkedPaths);
}

/**
 * Takes one demo out of the queue, as its row's remove button does: the other
 * rows keep their ticks and the selection follows its demo. Asks nothing; a
 * caller confirms a tracked demo first. Review's missing-demo Remove uses it
 * too (#1376). Returns false when the demo had already left the queue, or
 * when a Split or Repair of it runs, which a toast says (#2137).
 */
export function removeQueuedDemo(demo) {
  // By identity, not a row index captured earlier: a confirm awaited before
  // this call lets another delete or a Clear button shift every index.
  const idx = currentDemos.indexOf(demo);
  if (idx === -1) return false;
  // A Split or Repair of it may have started during that confirm (#2137).
  if (!refuseBusyDemos([demo]).length) return false;
  currentDemos.splice(idx, 1);
  // queue_state.js's remove returns the surviving selectedDemoIdx (the same
  // demo, shifted down; or a fresh default if the removed row was the one
  // selected), so the row highlight matches Highlight Details.
  const newSelectedIdx = currentOnDeleteDemo ? currentOnDeleteDemo(idx, currentDemos) : null;
  logFrontendEvent(STRINGS.WORKSPACE.rowDeleteLog(demo.name || demo.path, isDemoTracked(demo) ? STRINGS.WORKSPACE.TRACKED_NOTE_SUFFIX : ''));
  renderMasterList(currentDemos, newSelectedIdx, currentOnSelectDemo);
  return true;
}

/**
 * Removes one demo from the queue the way its row's garbage can does:
 * frictionless for an untracked demo (matches Clear Untracked/Clear Selected,
 * nothing worth protecting); a tracked one gets the same Clear Selected/All
 * modal (Save-First included) via main.js's callback, or a plain confirm only
 * if that was never wired up. Resolves whether the demo was removed.
 */
export async function removeQueuedDemoAsking(demo) {
  // Refused before the confirm, not after it (#2137).
  if (!refuseBusyDemos([demo]).length) return false;
  if (isDemoTracked(demo)) {
    const proceed = currentOnRequestTrackedDeleteConfirm
      ? await currentOnRequestTrackedDeleteConfirm(demo)
      : await themedConfirm(STRINGS.WORKSPACE.removeDemoConfirm(demo.name || demo.path), { destructive: true });
    if (!proceed) return false;
  }
  return removeQueuedDemo(demo);
}

/** Clears all row checkboxes — call when none of them means anything any
 *  more (a project opened). A change that leaves demos in the queue (the Clear
 *  actions, a Split's or Repair's swap) puts their ticks back right after,
 *  with setCheckedDemoPaths below (queue_state.js's keepTicksInQueue). */
export function clearCheckedPaths() {
  checkedPaths.clear();
  ticks.forgetAnchor();
  const selectAllCb = document.querySelector('#master-select-all-cb');
  if (selectAllCb) { selectAllCb.checked = false; selectAllCb.indeterminate = false; }
  syncClearSelectedButtonState();
}

/** Replaces the checked set outright — used to keep the ticks of the demos
 *  still in the queue when its list is swapped (queue_state.js's
 *  keepTicksInQueue), a row the search hides included: clearCheckedPaths()
 *  resets everything, rows the action never saw too. Draws nothing: the
 *  boxes follow on the next renderMasterList. */
export function setCheckedDemoPaths(paths) {
  checkedPaths.clear();
  ticks.forgetAnchor();
  (paths || []).forEach((p) => checkedPaths.add(p));
  syncClearSelectedButtonState();
}

/** Clear Selected only makes sense with something checked. Runs on every draw
 *  and every change of the ticks, so the new look hears of them here. */
function syncClearSelectedButtonState() {
  currentLook?.changed({ same: currentSame });
  const btn = document.querySelector('#clear-selected-btn');
  if (btn) btn.disabled = checkedPaths.size === 0;
}

/** Tracked only is dimmed while no demo is tracked, since it would hide every
 *  demo; once on, it stays clickable so it can be turned off. */
function syncTrackedOnlyControl() {
  const cb = document.querySelector('#master-tracked-only-cb');
  if (!cb) return;
  const label = cb.closest('label');
  const off = !cb.checked && !currentDemos.some(isDemoTracked);
  cb.disabled = off;
  label?.classList.toggle('is-disabled', off);
  if (label) label.title = off ? STRINGS.WORKSPACE.TRACKED_ONLY_NONE_TITLE : STRINGS.WORKSPACE.TRACKED_ONLY_TITLE;
}

function syncSelectAllCheckboxState(visibleDemos) {
  const selectAllCb = document.querySelector('#master-select-all-cb');
  if (!selectAllCb) return;
  const visiblePaths = visibleDemos.map(d => d.path);
  const checkedVisible = visiblePaths.filter(p => checkedPaths.has(p));
  selectAllCb.checked = visiblePaths.length > 0 && checkedVisible.length === visiblePaths.length;
  selectAllCb.indeterminate = checkedVisible.length > 0 && checkedVisible.length < visiblePaths.length;
}

// ── Render ───────────────────────────────────────────────────────────────────

export function renderMasterList(demos, selectedDemoIdx, onSelectDemo) {
  if (demos !== currentDemos) {
    currentDemos = demos || [];
  }
  if (onSelectDemo) {
    currentOnSelectDemo = onSelectDemo;
  }
  if (Number.isInteger(selectedDemoIdx) && currentDemos[selectedDemoIdx]) {
    quickFilters.keepPath = currentDemos[selectedDemoIdx].path;
  }
  syncTrackedOnlyControl();
  currentMissingDemos.draw(currentDemos);
  currentAttentionView.draw(currentDemos);

  const tableBody = document.querySelector('#master-demo-table-body');
  if (!tableBody) return;
  tableBody.innerHTML = '';
  renderPlayerFilterOptions();
  lookUpMissingRecorders();

  if (!currentDemos || currentDemos.length === 0) {
    tableBody.innerHTML =
      `<tr><td colspan="7" class="table-empty">${STRINGS.WORKSPACE.TABLE_EMPTY_NO_DEMOS_IN_DIRS}</td></tr>`;
    renderQueueTotals([], 0);
    shownDemos = [];
    ticks.startDraw([]);
    // Notify only on the transition INTO empty, not on every re-render of an
    // already-empty queue. Without this guard, a currentOnSelectDemo(null,
    // null) implementation that calls renderDetailView (Load Session's does)
    // can cascade back into detail_pane.js's onSelectionChange callback,
    // which calls renderMasterList again — still empty, notifies again,
    // forever. Real crash: RangeError, Maximum call stack size exceeded,
    // hit via Clear All emptying the queue after a session had been loaded.
    if (!wasEmptyQueue) {
      wasEmptyQueue = true;
      if (currentOnSelectDemo) currentOnSelectDemo(null, null);
    }
    clearCheckedPaths();
    return;
  }
  wasEmptyQueue = false;

  const searchInput = document.querySelector('#demo-search-input');
  if (searchInput && searchInput.value !== undefined) {
    currentSearchTerm = searchInput.value.toLowerCase().trim();
  }

  const filteredDemos = getVisibleDemos();
  renderQueueTotals(filteredDemos, currentDemos.length, currentSame);

  if (filteredDemos.length === 0) {
    tableBody.innerHTML =
      `<tr><td colspan="7" class="table-empty">${STRINGS.WORKSPACE.TABLE_EMPTY_NO_MATCH_SEARCH}</td></tr>`;
    shownDemos = [];
    ticks.startDraw([]);
    syncClearSelectedButtonState();
    return;
  }

  // Drop checkboxes for demos no longer in the list at all (deleted, or a
  // fresh scan/load replaced the array) so the Set can't accumulate stale
  // paths that no row will ever un-check.
  const allPaths = new Set(currentDemos.map(d => d.path));
  Array.from(checkedPaths).forEach(p => { if (!allPaths.has(p)) checkedPaths.delete(p); });
  syncClearSelectedButtonState();

  const arranged = queueRows(filteredDemos);
  shownDemos = filteredDemos;
  // What a shift-click covers: the demos in the order drawn (a folded
  // group's parts count, a part listed twice once).
  ticks.startDraw(demosInRowOrder(arranged).map((d) => d.path));
  let headingCount = 0;
  arranged.forEach(({ header, demo, group, shown, part }) => {
    if (group) {
      tableBody.appendChild(groupQueueRow(group, shown, selectedDemoIdx, tableBody));
      return;
    }
    if (header) {
      tableBody.appendChild(headingRow(header, {
        index: headingCount++,
        isChecked: (p) => checkedPaths.has(p),
        onTick: (paths, ticked) => ticks.tickGroup(paths, ticked, (n, t) => STRINGS.WORKSPACE.headingCheckLog(header.text, n, t)),
      }));
      return;
    }
    const originalIdx = currentDemos.indexOf(demo);
    // Every count column counts only the recording player's own streaks,
    // matching Highlight Details' cards.
    const ownStreaks = listedStreaks(demo);

    // ── Derive live column values ─────────────────────────────────────────
    const selected    = ownStreaks.filter((s) => s.selected === true).length;

    const tr = document.createElement('tr');
    tr.style.borderBottom = '1px solid var(--border-soft)';
    tr.style.cursor = 'pointer';

    if (selectedDemoIdx === originalIdx) {
      tr.classList.add('table-row-selected');
    }

    // ── Build cells ───────────────────────────────────────────────────────
    // Col 1: Row checkbox (Clear Selected)
    const tdCheck = document.createElement('td');
    tdCheck.style.padding = '6px 8px';
    tdCheck.style.textAlign = 'center';
    const rowCb = document.createElement('input');
    rowCb.type = 'checkbox';
    rowCb.checked = checkedPaths.has(demo.path);
    rowCb.title = STRINGS.WORKSPACE.ROW_CHECK_TITLE;
    rowCb.setAttribute('aria-label', STRINGS.WORKSPACE.rowCheckLabel(demo.name));
    ticks.addRow(demo.path, rowCb);
    rowCb.addEventListener('click', (e) => {
      e.stopPropagation(); // don't select the row
      ticks.clickRow(demo.path, e, STRINGS.WORKSPACE.rangeCheckLog);
    });
    rowCb.addEventListener('change', (e) => {
      if (e.target.checked) checkedPaths.add(demo.path);
      else checkedPaths.delete(demo.path);
      ticks.rowChanged();
    });
    tdCheck.appendChild(rowCb);

    // Col 2: Demo name — plus a bookmark badge when the demo has tracked
    // work on it (isDemoTracked, take_index.js), the same predicate Clear
    // Untracked uses, so the row that survives it is visibly explained
    // rather than just a mystery afterward.
    const tdName = document.createElement('td');
    tdName.className = 'queue-name-cell';
    tdName.style.padding = '6px 8px';
    tdName.style.fontWeight = 'bold';
    tdName.style.display = 'flex';
    tdName.style.alignItems = 'center';
    tdName.style.gap = '5px';
    // A part listed under its group's row (#1646).
    if (part) tdName.style.paddingLeft = '28px';

    // Name comes first (not the badge) so every row's text starts at the
    // same spot — a badge only some rows have would otherwise push the
    // name over inconsistently and leave them visually unaligned.
    const nameSpan = document.createElement('span');
    // min-width: 0 overrides the flex-item default of min-width: auto,
    // which otherwise refuses to shrink below the untruncated text's
    // intrinsic width and silently defeats the ellipsis below.
    nameSpan.style.minWidth = '0';
    nameSpan.style.flex = '1 1 auto';
    nameSpan.style.overflow = 'hidden';
    nameSpan.style.textOverflow = 'ellipsis';
    nameSpan.style.whiteSpace = 'nowrap';
    // The full path as the tooltip: a long name is cut to fit (queue-name-cell).
    nameSpan.title = demo.path || demo.name || '';
    nameSpan.textContent = demo.name || STRINGS.WORKSPACE.EMPTY_DASH;
    tdName.appendChild(nameSpan);

    // Set by project_demos.js (#21): on project load, at Start Capture Batch,
    // and when demo_file_recheck.js finds a file gone while Studio is open.
    if (demo.missing) {
      nameSpan.style.color = 'var(--danger-light)';
      const missingBadge = document.createElement('span');
      missingBadge.textContent = STRINGS.WORKSPACE.MISSING_BADGE;
      missingBadge.title = STRINGS.WORKSPACE.missingBadgeTitle(demo.path);
      missingBadge.style.cssText = 'flex-shrink:0;font-size:0.75em;font-weight:normal;color:var(--danger-light);border:1px solid var(--danger-light);border-radius:2px;padding:0 4px;cursor:help;';
      tdName.appendChild(missingBadge);
    }

    // More entities in a snapshot than the game's engine takes (#207).
    const limitBadge = overLimitBadge(demo);
    if (limitBadge) tdName.appendChild(limitBadge);

    // No frame holds the recorder's view: captures come out frozen (#920).
    const cameraBadge = noCameraDataBadge(demo);
    if (cameraBadge) tdName.appendChild(cameraBadge);

    // More than one map: only the first is used until it's split (#217).
    const multiMap = multiMapHint(demo, currentOnSplitDemo, { onAddPieces: currentOnAddPieces });
    if (multiMap) tdName.appendChild(multiMap);

    // One half split by reconnects, kept as a group (#1646).
    const groupBadge = currentGroupBadge(demo);
    if (groupBadge) tdName.appendChild(groupBadge);

    // Damaged partway: it plays only up to its first gap (#15), or up to
    // the cut when it was cut off before its end (#1983).
    const repairHint = damagedRepairHint(demo, currentRepairHandlers) ?? stalledRepairHint(demo, currentRepairHandlers);
    if (repairHint) tdName.appendChild(repairHint);

    const demoIsTracked = isDemoTracked(demo);
    if (demoIsTracked) {
      tdName.appendChild(trackedBadge(STRINGS.WORKSPACE.trackedBadgeTooltip(describeTrackedReasons(demo))));
    }

    // Col 3: Highlights (total streak count, recording player only)  [M2]
    const tdYield = document.createElement('td');
    tdYield.style.padding = '6px 8px';
    tdYield.style.textAlign = 'center';
    tdYield.textContent = `${ownStreaks.length}`;

    // Col 4: Selected count — how many of this demo's highlights are checked
    // for the next capture batch, same predicate refreshLaunchGuard uses.
    const tdSelected = document.createElement('td');
    tdSelected.style.padding = '6px 8px';
    tdSelected.style.textAlign = 'center';
    tdSelected.style.color = selected > 0 ? 'var(--info-light)' : ZERO_COUNT_COLOR;
    tdSelected.textContent = selected;

    // Col 5: Status, Pending / Captured / Rendered in one cell; col 6: Review,
    // unmarked / Keep / Maybe / Skip (queue_counts.js).
    const tdStatus = countsCell(statusCounts(ownStreaks));
    const tdReview = countsCell(reviewCounts(ownStreaks, (s) => !!currentSame.repeatOf(s), currentSame.markOf));

    // Col 7: Actions — remove-from-queue only, no status badge  [M3]
    const tdActions = document.createElement('td');
    tdActions.style.padding = '6px 8px';
    tdActions.style.textAlign = 'center';

    // Same inline SVG list_editor.js uses for Capture Output/Custom Commands
    // rows, not the 🗑 emoji — WebView2 renders that emoji as a flat
    // monochrome glyph that ignores CSS `color` and reads as a pause icon.
    const deleteBtn = document.createElement('button');
    deleteBtn.type = 'button';
    deleteBtn.className = 'list-editor-remove-btn';
    deleteBtn.innerHTML = TRASH_ICON_SVG;
    deleteBtn.title = STRINGS.WORKSPACE.REMOVE_DEMO_TITLE;
    deleteBtn.setAttribute('aria-label', STRINGS.WORKSPACE.REMOVE_DEMO_TITLE);
    deleteBtn.addEventListener('click', async (e) => {
      e.stopPropagation(); // do not select the row when deleting
      await removeQueuedDemoAsking(demo);
    });
    // A match a missing-demo search found and nobody has used yet (on load,
    // one the user left as missing; while open, a file renamed or moved):
    // one click to use it after all.
    // The buttons sit under the name, not in the Actions cell: a wider
    // Actions column shifted every other column when a row turned missing or
    // came back, and it cannot fit them at 1280 wide (#1513).
    const missingActions = document.createElement('div');
    missingActions.className = 'queue-missing-actions';
    if (demo.missing && demo.foundAt && currentOnUseFoundCopy) {
      const useBtn = document.createElement('button');
      useBtn.type = 'button';
      useBtn.className = 'use-found-copy-btn';
      useBtn.textContent = STRINGS.WORKSPACE.USE_FOUND_COPY_BUTTON;
      useBtn.title = STRINGS.WORKSPACE.useFoundCopyTitle(demo.foundAt);
      useBtn.style.cssText = 'font-size:0.8em;padding:1px 6px;';
      useBtn.addEventListener('click', (e) => {
        e.stopPropagation(); // do not select the row
        currentOnUseFoundCopy(demo);
      });
      missingActions.appendChild(useBtn);
    }
    if (demo.missing && currentOnLocateDemo) {
      const locateBtn = document.createElement('button');
      locateBtn.type = 'button';
      locateBtn.className = 'locate-demo-btn';
      locateBtn.textContent = STRINGS.WORKSPACE.LOCATE_DEMO_BUTTON;
      locateBtn.title = STRINGS.WORKSPACE.LOCATE_DEMO_TITLE;
      locateBtn.style.cssText = 'font-size:0.8em;padding:1px 6px;';
      locateBtn.addEventListener('click', (e) => {
        e.stopPropagation(); // do not select the row
        currentOnLocateDemo(demo);
      });
      missingActions.appendChild(locateBtn);
    }
    const lookAgainBtn = demo.missing ? currentMissingDemos.lookAgainButton(demo) : null;
    if (lookAgainBtn) missingActions.appendChild(lookAgainBtn);
    if (missingActions.childElementCount) tdName.appendChild(missingActions);
    tdActions.appendChild(deleteBtn);

    tr.appendChild(tdCheck);
    tr.appendChild(tdName);
    tr.appendChild(tdYield);
    tr.appendChild(tdSelected);
    tr.appendChild(tdStatus);
    tr.appendChild(tdReview);
    tr.appendChild(tdActions);

    // Row click selects the demo (but not when clicking the delete btn)
    tr.addEventListener('click', () => {
      const allRows = tableBody.querySelectorAll('tr');
      allRows.forEach((r) => r.classList.remove('table-row-selected'));
      tr.classList.add('table-row-selected');
      quickFilters.keepPath = demo.path;
      if (currentOnSelectDemo) currentOnSelectDemo(demo, originalIdx);
    });

    // Right-click, or the Menu key / Shift+F10 on the focused row (#1111).
    // A menu key press also raises a contextmenu event of its own, which the
    // keydown has already answered.
    // -1: a click focuses the row (so the Menu key works) but Tab still goes
    // straight from checkbox to Remove instead of stopping on every row.
    tr.tabIndex = -1;
    tr.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      if (performance.now() - lastMenuKeyAt < SAME_KEY_PRESS_MS) return;
      openRowMenu(demo, tr, e, e.clientX === 0 && e.clientY === 0);
    });
    tr.addEventListener('keydown', (e) => {
      if (e.key !== 'ContextMenu' && !(e.shiftKey && e.key === 'F10')) return;
      e.preventDefault();
      lastMenuKeyAt = performance.now();
      openRowMenu(demo, tr, e, true);
    });

    currentLook?.demoRow(tr, { demo, part, same: currentSame });
    tableBody.appendChild(tr);
  });

  syncSelectAllCheckboxState(filteredDemos);
}
