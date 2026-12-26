import { switchNavTab } from './nav.js';
import { openAnalyzerDemo } from './analyzer_pane.js';
import { launchDemoPreview, checkEngineProcesses, killEngineProcesses, sendPreviewToRunningGame, takeCaptureStates, locateRenderedVideos, revealInExplorer, logFrontendEvent } from './ipc_bridge.js';
import { isRefusedPreview } from './preview_error.js';
import { closeGameWithOtherSettings } from './running_game_guard.js';
import { showToast } from './toast.js';
import { ensureSteamReady } from './steam_guard.js';
import { isRangeModified as isKillRangeModified, setStatusByHand, restoreStatus, isSkipped, setCuration, CURATION } from './take_index.js';
import { STRINGS } from './strings.js';
import { automaticClipName } from './clip_name.js';
import { getClipNameTemplate, refreshClipNamePreview } from './clip_name_ui.js';
import { previewIsStarting, toastPreviewCopies, watchPreviewCopies } from './copy_progress.js';
import { warnUnsupportedEngineBuild } from './engine_build_warning.js';
import { confirmNoCameraData } from './camera_data.js';
import { confirmCutOffDemos, cutOffStopLine, demoToPreview } from './cut_off_demos.js';
import { confirmMissingWads } from './missing_wads.js';
import { highlightStartSeconds, highlightDurationSeconds } from './highlight_time.js';
import { clockFloor, durationText } from './time_format.js';
import { refreshAfterTyping } from './input_refresh.js';
import { statusColor as colorOfStatus } from './status_colors.js';
import { escapeHtml } from './html.js';
import { playersOf, matchesPlayer } from './detail_player_filter.js';
import { headshotsCell } from './headshots.js';
import { flagTagChips } from './flag_tags.js';
import { sameHighlightNote } from './same_highlight_notes.js';
import { leftForHandTick, handTickTitle, wireUseOnBoth, redrawSameRow, rememberSameNote, rowDim } from './same_highlight_rows.js';
import { NO_SAME_HIGHLIGHTS } from './queue_same_highlights.js';
import { createCaptureHistory } from './capture_history.js';
import { updateStreakVisuals } from './streak_visuals.js';
import { partChipHtml, groupName } from './queue_group_row.js';
import { previewPartOf } from './demo_groups_logic.js';
import { shiftTickStreaks } from './streak_range_tick.js';
import { detailDamageWarning } from './detail_damage_warning.js';
import { tryHeaderHtml, tryCellHtml, wireTryButtons } from './watch_in_game_cell.js';
import { previewHookDllRefusal } from './hook_dll_check.js';

let currentDemo = null;
let currentDemoIdx = null;
// The demos whose highlights the table lists: the selected demo, or every
// part of its demo group first part first (#1646 part 2).
let currentParts = [];
// demo_groups.js's `viewOf(demo)`: the group's view, or null.
let currentViewOf = () => null;

/** Sets how Highlight Details finds a demo's group (demo_groups.js, #1646):
 *  `viewOf(demo)` returns demo_groups_logic.js's groupView, or null. */
export function setDetailGroupParts(viewOf) {
  currentViewOf = viewOf;
}

/** The demos the selected demo's list covers as they are now: every part of
 *  its group, or the demo alone. Read at the moment of a click, so a group
 *  changed since the table was drawn can't send ticks to demos it no longer
 *  lists. */
function liveParts() {
  if (!currentDemo) return [];
  return currentViewOf(currentDemo)?.parts || [currentDemo];
}
// The Player filter's pick (a name, '' for everyone), for a demo with no
// single recorder (#247). Kept across demos; a demo without that player
// shows everyone (detail_player_filter.js).
let detailPlayer = '';
// Optional callback supplied by main.js — re-runs capture_pane.js's disk
// space launch guard, since toggling a streak's selection changes the
// required-bytes side of that comparison. Fired on every renderDetailView()
// call, including pure re-renders (selecting a different demo, a capture/
// render finishing) — NOT a signal that something was edited. See
// currentOnDirty below for that.
let currentOnSelectionChange = null;
// Optional callback supplied by main.js — marks the project dirty. Fired
// only from the actual field-edit listeners below (checkbox, kill range,
// status, notes), never from a plain re-render, so loading a session or
// switching the selected demo doesn't falsely flag unsaved changes.
let currentOnDirty = null;
// The project's Teams list (#445), for the automatic clip name's
// {team_name} and {opponent}.
let currentGetProjectTeams = () => null;
// Each row's capture history (#439), made once the project's take index is known.
let captureHistory = null;
// demo_file_recheck.js's ensurePresent: Launch Preview and the analyzer button
// look at the demo's file first, so one renamed away says so (#21).
let currentEnsureDemoFiles = async () => true;
// local_copies.js's offer: Launch Preview asks before it plays a demo from
// Google Drive (#1993).
let currentOfferLocalCopies = async () => true;
// review_mode.js's: a review running in the game refuses a preview, and says so.
let currentRefusePreview = () => false;
// queue_same_highlights.js's lookups (#1584): the highlight another copy of
// the recording holds in this one's place, and the answers on the other copy.
let currentSame = NO_SAME_HIGHLIGHTS;

// The first argument (every demo) names the highlights a take is shared with
// (capture_history.js).
export function initDetailPane(getAllDemos, onSelectionChange, onDirty, { getProjectTeams, getTakeIndex, ensureDemoFiles, offerLocalCopies, refusePreview, sameHighlights } = {}) {
  currentOnSelectionChange = onSelectionChange || null;
  currentOnDirty = onDirty || null;
  if (getProjectTeams) currentGetProjectTeams = getProjectTeams;
  if (ensureDemoFiles) currentEnsureDemoFiles = ensureDemoFiles;
  if (offerLocalCopies) currentOfferLocalCopies = offerLocalCopies;
  if (refusePreview) currentRefusePreview = refusePreview;
  if (sameHighlights) currentSame = sameHighlights;
  captureHistory = getTakeIndex
    ? createCaptureHistory({ getTakeIndex, getDemos: getAllDemos, fetchStates: takeCaptureStates, locateVideos: locateRenderedVideos, reveal: revealInExplorer })
    : null;
}

// ── Running Process Guard (Half-Life Preview Detector) ────────────────────────
// launch_demo_preview launches HLAE; doing that while a prior hl.exe/hlae.exe
// is still alive corrupts the new session. When checkEngineProcesses()
// reports a conflict, the launch is parked here until the user resolves it
// via the modal (Force Relaunch / Cancel) instead of proceeding blind.
//
// `pendingLaunch.run` is a generic no-arg callback so this one shared modal
// can park intents from other panes too (e.g. capture_pane.js's standalone
// "Launch Game" button) without each caller needing its own
// duplicate set of click listeners on the same modal buttons.
let pendingLaunch = null;

function showProcessDetectorModal() {
  const modal = document.querySelector('#process-detector-modal');
  if (modal) modal.style.display = 'flex';
}

function hideProcessDetectorModal() {
  const modal = document.querySelector('#process-detector-modal');
  if (modal) modal.style.display = 'none';
}

/** Parks a launch intent behind the Half-Life Preview Detector modal —
 *  `runFn` is invoked (no args) once the user picks "Force Relaunch" and any
 *  prior hl.exe/hlae.exe instance has been killed. Exported so other panes
 *  can reuse the same guarded-launch flow instead of duplicating it.
 *
 *  Pass `{ forBatch: true }` for a capture batch, which fails for a different
 *  reason. */
export function requestProcessGuardedLaunch(runFn, options = {}) {
  pendingLaunch = { run: runFn };
  applyProcessModalCopy(options.forBatch === true);
  showProcessDetectorModal();
}

// The modal is shared, so its wording has to match whichever intent parked the
// launch. A preview corrupts a session quietly; a batch is refused outright by
// the engine, and only after every demo has already been patched.
function applyProcessModalCopy(forBatch) {
  const parts = [
    ['#process-modal-title', forBatch ? 'TITLE_BATCH' : 'TITLE'],
    ['#process-modal-body', forBatch ? 'BODY_BATCH' : 'BODY'],
  ];
  for (const [selector, key] of parts) {
    const el = document.querySelector(selector);
    if (!el) continue;
    // Both the attribute and the text: the text is what is on screen now, the
    // attribute is what a later language switch re-reads.
    el.dataset.str = `PROCESS_DETECTOR_MODAL.${key}`;
    el.textContent = STRINGS.PROCESS_DETECTOR_MODAL[key];
  }
}

/** Reflects current demo-load state onto the Launch Preview button —
 *  disabled only when there is no demo to act on at all, or while a preview
 *  starts (picking another demo comes here too, and must not let a second one
 *  start). It is not gated on highlight selection
 *  (see #128): clicking with nothing checked now reaches the backend and
 *  surfaces its own "No highlights selected to preview." error as a toast,
 *  rather than silently no-op'ing with zero feedback. */
function updatePreviewButtonStates() {
  const launchBtn = document.querySelector('#btn-launch-preview');
  if (launchBtn) {
    launchBtn.disabled = !currentDemo || previewIsStarting();
  }
  if (currentOnSelectionChange) currentOnSelectionChange();
}

// Re-exported: the recompute lives in streak_visuals.js so the pure Review code can call it too.
export { updateStreakVisuals };

/** Selects every currently-visible (Player filtered) streak in
 *  `currentDemo` — the header checkbox's checked state. Only the rows on
 *  screen: selecting the raw list once checked highlights that were never
 *  rendered and could not be unchecked. The batch groups by (demo, target player), so
 *  each of those became its own chained demo: one 15-row table produced five
 *  passes over the same file. */
function selectAllVisibleStreaks() {
  if (!currentDemo) return 0;
  let changed = 0;
  liveParts().forEach((part) => (part.streaks || []).forEach(s => {
    // A Skip row stays unticked: it's locked out of every batch (#44). A row
    // another copy stands in for, or says Skip for, is left for a tick by hand (#1584).
    if (isVisibleStreak(part, s) && !isSkipped(s) && !leftForHandTick(currentSame, s) && !s.selected) {
      s.selected = true;
      changed += 1;
    }
  }));
  renderDetailView(currentDemo, currentDemoIdx);
  return changed;
}

/** Deselects every streak in `currentDemo` — the header checkbox's
 *  unchecked state. Deliberately NOT filtered, unlike selectAllVisibleStreaks.
 *  This is the escape hatch: if anything ever selects a streak the table does
 *  not show, this is what clears it. Erring wide costs nothing here; erring
 *  narrow leaves a capture running that nobody asked for. */
function deselectAllStreaks() {
  if (!currentDemo) return 0;
  let changed = 0;
  liveParts().forEach((part) => (part.streaks || []).forEach(s => {
    if (s.selected) {
      s.selected = false;
      changed += 1;
    }
  }));
  renderDetailView(currentDemo, currentDemoIdx);
  return changed;
}

// Initialize event listeners for detail pane buttons
window.addEventListener("DOMContentLoaded", () => {
  const btnLaunchPreview = document.querySelector('#btn-launch-preview');

  /** Actually invokes launch_demo_preview — shared by the direct click path
   *  (no conflicting process) and the modal's Force Relaunch path. */
  async function performLaunchPreview(hlaePath, hlPath, highlights) {
    const goldsrcHooksDllPath = document.querySelector('#goldsrc-hooks-dll-path-input')?.value?.trim() || null;
    // A demo over the engine's entity limit plays a trimmed copy (#207),
    // made first: the line under the header shows its steps.
    const endPreviewWork = await watchPreviewCopies(updatePreviewButtonStates);
    try {
      const copies = await launchDemoPreview(hlaePath, hlPath, highlights, goldsrcHooksDllPath);
      showToast(STRINGS.HIGHLIGHTS.PREVIEW_LAUNCHING_TOAST, 'info');
      toastPreviewCopies(copies);
      warnUnsupportedEngineBuild();
    } catch {
      // Already toasted by ipc_bridge.js.
    } finally {
      endPreviewWork();
    }
  }

  // The game is already open: if DoD Studio started it, its hook DLL takes
  // console commands, so the preview goes straight to it (#413). Resolves true
  // when it did, or when the demo was refused (no relaunch plays it either,
  // #2269); false leaves the caller to show the "already running" prompt.
  async function sendPreviewToOpenGame(hlaePath, hlPath, highlights) {
    const goldsrcHooksDllPath = document.querySelector('#goldsrc-hooks-dll-path-input')?.value?.trim() || null;
    const endPreviewWork = await watchPreviewCopies(updatePreviewButtonStates);
    try {
      const sent = await sendPreviewToRunningGame(hlaePath, hlPath, highlights, goldsrcHooksDllPath);
      if (sent) {
        showToast(STRINGS.HIGHLIGHTS.sentToRunningGame(sent.command), 'success');
        toastPreviewCopies(sent.copies);
        return true;
      }
      return false;
    } catch (err) {
      // Already toasted by ipc_bridge.js. A failed send still offers the
      // prompt's way on; a refusal leaves the open game alone.
      return isRefusedPreview(err);
    } finally {
      endPreviewWork();
    }
  }

  if (btnLaunchPreview) {
    btnLaunchPreview.addEventListener('click', async () => {
      const hlaePath = document.querySelector('#hlae-path-input')?.value?.trim();
      const hlPath = document.querySelector('#hl-path-input')?.value?.trim();
      if (!hlaePath || !hlPath) {
        showToast(STRINGS.HIGHLIGHTS.HLAE_PATH_REQUIRED, 'error');
        return;
      }
      if (!currentDemo || !currentDemo.streaks) return;
      // The game refuses a preview while a review runs (#880), after Studio
      // had said it was sent: nothing is asked, copied or sent.
      if (currentRefusePreview()) return;
      // A group previews one part: the one holding the first ticked
      // highlight, else the first (#1646); a preview plays one demo file.
      // Read at the click, so a demo opened during the check below isn't
      // the one previewed (#2409's review).
      const parts = liveParts();
      let previewDemo = previewPartOf(parts) || currentDemo;
      // Disabled while it looks: a file on a sleeping drive can take a while.
      btnLaunchPreview.disabled = true;
      // Before the demo file check, the Google Drive question and copy and
      // Repair first, none of which a preview refused for its hook DLL needs
      // (#2409's review).
      const noHookDll = await previewHookDllRefusal();
      if (noHookDll) {
        updatePreviewButtonStates();
        return showToast(STRINGS.IPC.previewFailed(noHookDll), 'error');
      }
      if (parts.length > 1) {
        logFrontendEvent(STRINGS.DEMO_GROUPS.previewPartLog(previewDemo.name || previewDemo.path, parts.length));
        showToast(STRINGS.DEMO_GROUPS.previewPartToast(previewDemo.name || previewDemo.path), 'info');
      }
      const present = (await currentEnsureDemoFiles([previewDemo])) && (await currentOfferLocalCopies([previewDemo]));
      // A demo cut off before its end plays up to the cut; Repair first
      // swaps its repaired copy into the queue, which is previewed instead
      // (#1983); a row's Repair & Split it waited on stops it (logged). Still disabled while it repairs.
      const cut = present ? await confirmCutOffDemos([previewDemo.path], { preview: true, demos: [previewDemo] }) : { go: false };
      updatePreviewButtonStates();
      // Greyed out, the button couldn't get the focus back from a question.
      if (document.activeElement === document.body) btnLaunchPreview.focus({ preventScroll: true });
      if (!cut.go) return cut.split?.length && showToast(cutOffStopLine(cut, true), 'error');
      const toPreview = demoToPreview(previewDemo, cut);
      if (!toPreview) {
        logFrontendEvent(STRINGS.REPAIR.cutOffPicksLostLog(true, STRINGS.REPAIR.CUT_OFF_PREVIEW_LOST));
        showToast(STRINGS.REPAIR.CUT_OFF_PREVIEW_LOST, 'error');
        return;
      }
      previewDemo = toPreview;
      const highlights = allPreviewableStreaks(previewDemo);
      // A demo with no camera data plays as a frozen view (#920).
      if (!(await confirmNoCameraData([previewDemo], { preview: true }))) return;
      // A map missing a WAD file stops the game as it loads (#1592).
      if (!(await confirmMissingWads([previewDemo.path], hlPath))) return;
      // A game started with other launch settings is never sent the preview
      // (#666): asked to close it, or stop here.
      const goldsrcHooksDllPath = document.querySelector('#goldsrc-hooks-dll-path-input')?.value?.trim() || null;
      const launchRequest = { hlae_path: hlaePath, game_path: hlPath, goldsrc_hooks_dll_path: goldsrcHooksDllPath };
      if (!(await closeGameWithOtherSettings(launchRequest, { button: btnLaunchPreview }))) return;

      let engineAlreadyRunning = false;
      try {
        engineAlreadyRunning = await checkEngineProcesses();
      } catch {
        // Already toasted by ipc_bridge.js — fail open rather than blocking
        // a legitimate launch just because the detector itself errored.
      }

      if (engineAlreadyRunning) {
        if (await sendPreviewToOpenGame(hlaePath, hlPath, highlights)) return;
        requestProcessGuardedLaunch(() => performLaunchPreview(hlaePath, hlPath, highlights));
        return;
      }

      if (!(await ensureSteamReady())) return;
      await performLaunchPreview(hlaePath, hlPath, highlights);
    });
  }

  const processModalForceRelaunchBtn = document.querySelector('#process-modal-force-relaunch-btn');
  if (processModalForceRelaunchBtn) {
    processModalForceRelaunchBtn.addEventListener('click', async () => {
      if (!pendingLaunch) {
        hideProcessDetectorModal();
        return;
      }
      const { run } = pendingLaunch;
      processModalForceRelaunchBtn.disabled = true;
      try {
        await killEngineProcesses();
      } catch {
        // Already toasted by ipc_bridge.js.
      }
      await new Promise(resolve => setTimeout(resolve, 500));
      processModalForceRelaunchBtn.disabled = false;
      pendingLaunch = null;
      hideProcessDetectorModal();
      await run();
    });
  }

  const processModalCancelBtn = document.querySelector('#process-modal-cancel-btn');
  if (processModalCancelBtn) {
    processModalCancelBtn.addEventListener('click', () => {
      pendingLaunch = null;
      hideProcessDetectorModal();
    });
  }

});

/**
 * Whether a streak is one of the rows the Highlights table actually shows.
 *
 * Whose highlights `demo.streaks` holds is the scan's decision, the same one
 * the in-game Highlights tab makes (`analysis::highlights`: a POV demo's
 * recorder's, an HLTV demo's everyone's; #247 D18, #573). The table only
 * narrows them by the Player filter, shown when the rows are every player's,
 * and that matters to anything that acts on "all" rows.
 *
 * Select All uses this too. When it did not, it checked highlights that were
 * never rendered and could not be unchecked — and since the batch builder
 * groups by (demo, target player), each of those became its own chained demo.
 * One fifteen-row table turned into five passes over the same file.
 */
function isVisibleStreak(demo, streak) {
  if (!demo || !streak) return false;
  return !listsEveryPlayer(demo) || matchesPlayer(demo, streak, detailPlayer);
}

/** The rows are every player's, each naming whose it is: the demo has no
 *  single recorder (an HLTV demo, or a POV demo whose recorder can't be
 *  told), which the scan says by leaving `local_player_index` null. */
function listsEveryPlayer(demo) {
  return demo.local_player_index === null || demo.local_player_index === undefined;
}

/** Every one of `demo`'s highlights the Player filter shows, ticked or not.
 *  Previewing is how you decide what's worth checking in the first place,
 *  not a view of what's already checked (see #128). */
function allPreviewableStreaks(demo) {
  if (!demo || !demo.streaks) return [];
  return demo.streaks.filter(s => isVisibleStreak(demo, s));
}

export function renderDetailView(demo, selectedDemoIdx) {
  currentDemo = demo;
  currentDemoIdx = selectedDemoIdx;
  const groupView = demo ? currentViewOf(demo) : null;
  currentParts = groupView?.parts || (demo ? [demo] : []);
  updatePreviewButtonStates();

  const titleEl = document.querySelector('#detail-demo-title');
  const container = document.querySelector('#detail-streaks-container');
  const telemetryBtn = document.querySelector('#view-telemetry-btn');

  if (telemetryBtn) {
    if (!demo || !demo.path) {
      telemetryBtn.disabled = true;
      telemetryBtn.onclick = null;
    } else {
      telemetryBtn.disabled = false;
      telemetryBtn.onclick = async () => {
        if (!(await currentEnsureDemoFiles([demo]))) return;
        switchNavTab('demo-analyzer');
        openAnalyzerDemo(demo.path);
      };
    }
  }

  if (!titleEl || !container) return;

  if (!demo) {
    // No "(Select a Demo)" here — the empty-state message below already
    // says exactly that; repeating it in the title was pure redundancy.
    titleEl.textContent = STRINGS.HIGHLIGHTS.DEFAULT_TITLE;
    titleEl.title = '';
    container.innerHTML = `<p style="color: var(--text-muted);">${STRINGS.HIGHLIGHTS.EMPTY_SELECT_DEMO}</p>`;
    return;
  }

  const title = groupView
    ? STRINGS.HIGHLIGHTS.detailTitle(groupName(groupView))
    : STRINGS.HIGHLIGHTS.detailTitle(demo.name);
  titleEl.textContent = title;
  // CSS truncates this with an ellipsis at narrow widths (same treatment as
  // the Master Queue's demo-name column) — the title attribute keeps the
  // full name reachable on hover once it's cut off.
  titleEl.title = title;
  container.innerHTML = '';
  const damageWarning = detailDamageWarning(currentParts, { numbers: groupView?.numbers, count: groupView?.count, isVisible: isVisibleStreak });
  if (damageWarning) container.append(damageWarning);

  // A group lists every part's highlights, first part first, each row
  // working on the part it comes from (its clip name, uid and capture).
  const rows = currentParts.flatMap((part, partIdx) =>
    (part.streaks || []).map((streak, streakIdx) => ({ part, partIdx, streak, streakIdx })));
  if (rows.length === 0) {
    container.insertAdjacentHTML('beforeend', `<p style="color: var(--text-muted);">${STRINGS.HIGHLIGHTS.EMPTY_NO_STREAKS}</p>`);
    return;
  }

  // A demo with no single recorder (an HLTV demo) lists every player's
  // highlights, so each row says whose it is (#247, D18).
  const showPlayer = currentParts.some(listsEveryPlayer);

  const tableWrapper = document.createElement('div');
  tableWrapper.className = 'table-wrapper';
  const table = document.createElement('table');
  table.id = 'detail-streaks-table';
  table.innerHTML = `
    <thead>
      <tr>
        <th>${STRINGS.HIGHLIGHTS.COL_ROW_NUM}</th>
        <th>${STRINGS.HIGHLIGHTS.COL_SEL} <input type="checkbox" id="detail-select-all-cb" title="${STRINGS.HIGHLIGHTS.SELECT_ALL_CB_TITLE}" /></th>
        <th>${STRINGS.HIGHLIGHTS.COL_KILL_RANGE}</th>
        ${tryHeaderHtml()}
        <th>${STRINGS.HIGHLIGHTS.COL_KILLS}</th>
        <th title="${STRINGS.HIGHLIGHTS.COL_HEADSHOTS_TITLE}">${STRINGS.HIGHLIGHTS.COL_HEADSHOTS}</th>
        ${showPlayer ? `<th class="col-wide" title="${STRINGS.HIGHLIGHTS.COL_PLAYER_TITLE}">${STRINGS.HIGHLIGHTS.COL_PLAYER}</th>` : ''}
        <th class="col-wide">${STRINGS.HIGHLIGHTS.COL_TIME}</th>
        <th class="col-wide">${STRINGS.HIGHLIGHTS.COL_DUR}</th>
        <th class="col-stack">${showPlayer ? STRINGS.HIGHLIGHTS.COL_STACK_PLAYER : STRINGS.HIGHLIGHTS.COL_STACK}</th>
        <th>${STRINGS.HIGHLIGHTS.COL_STATUS}</th>
        <th class="col-clip-name">${STRINGS.HIGHLIGHTS.COL_CLIP_NAME}</th>
        <th title="${STRINGS.HIGHLIGHTS.COL_REVIEW_TITLE}">${STRINGS.HIGHLIGHTS.COL_REVIEW}</th>
        <th class="col-notes">${STRINGS.HIGHLIGHTS.COL_NOTES}</th>
        <th class="col-details">${STRINGS.HIGHLIGHTS.COL_DETAILS}</th>
      </tr>
    </thead>
    <tbody></tbody>
  `;
  const tbody = table.querySelector('tbody');

  // Sequential display numbering is tracked separately from the streak's
  // position in demo.streaks — the Player filter below skips entries,
  // and Row # must count only rows actually rendered (matches dev's
  // `filtered_indices` + `row_idx + 1` behavior), not the raw array index.
  let renderedRowNum = 0;

  // The header box's tri-state, over the rows shown. Skip rows can't be
  // ticked, so they don't count toward "all ticked"; nor do rows Select All
  // leaves for a tick by hand (#1584), unless ticked. Run again when a typed
  // note changes which rows those are (#1590).
  const syncSelectAllHeader = () => {
    const box = table.querySelector('#detail-select-all-cb');
    if (!box) return;
    const visibleStreaks = rows.filter(({ part, streak: s }) => isVisibleStreak(part, s) && !isSkipped(s)
      && (!leftForHandTick(currentSame, s) || s.selected)).map((r) => r.streak);
    const selectedVisible = visibleStreaks.filter(s => s.selected).length;
    box.checked = visibleStreaks.length > 0 && selectedVisible === visibleStreaks.length;
    box.indeterminate = selectedVisible > 0 && selectedVisible < visibleStreaks.length;
  };

  const tickBoxes = [];
  rows.forEach(({ part, partIdx, streak, streakIdx }) => {
    // The filter lives in isVisibleStreak so Select All applies exactly the
    // same rule. They disagreed once, and the result was five chained demos
    // from a fifteen-row table.
    if (!isVisibleStreak(part, streak)) {
      return;
    }

    // Opt-In Default
    if (streak.selected === undefined) {
      streak.selected = false;
    }
    if (streak.start_index === undefined) streak.start_index = 0;
    if (streak.end_index === undefined) {
      streak.end_index = Math.max((streak.kills || []).length - 1, 0);
    }

    renderedRowNum++;
    const rowNum = renderedRowNum;

    const tr = document.createElement('tr');
    tr.style.borderBottom = '1px solid var(--border-soft)';
    // #44: a Skip row is dimmed, unticked and locked.
    const skipped = isSkipped(streak);
    if (skipped) streak.selected = false;

    // Time matches the demo player's clock; see highlight_time.js (#464).
    const durSecs = highlightDurationSeconds(streak, part.tickrate);
    const timeStr = clockFloor(highlightStartSeconds(streak, part.tickrate));
    const partChip = groupView ? partChipHtml(part, groupView.numbers[partIdx], groupView.count) : '';

    // Details: precomputed weapon/timing chain from the backend
    // (e.g. "Rifle (+0:03) Rifle" — first kill weapon + gap + weapon chain).
    const timelineText = streak.timeline_string || STRINGS.HIGHLIGHTS.fallbackKillCount(streak.kill_count);

    // Shared with the Master Demo Queue's columns (status_colors.js, #527).
    const statusLabel = streak.status || STRINGS.HIGHLIGHTS.STATUS_UNSET_DEFAULT;
    const statusColor = colorOfStatus(statusLabel);

    const maxKillIdx = Math.max((streak.kills || []).length - 1, 0);
    const isRangeModified = isKillRangeModified(streak);

    // Set by capture_pane.js's capture_takes_verified handler when this
    // highlight's take was an overlap merge covering more than one highlight
    // (builder/blocks.rs's cut_blocks) — surfaced so it's obvious at a glance why
    // two rows flipped to Captured together instead of independently.
    const mergedBadge = streak.mergedTakeKey
      ? `<span title="${STRINGS.HIGHLIGHTS.mergedBadgeTitle(streak.mergedCount)}" style="margin-left:6px;font-size:0.75em;color:var(--warn-deep);border:1px solid var(--warn-deep);border-radius:2px;padding:1px 4px;cursor:help;">${escapeHtml(STRINGS.HIGHLIGHTS.mergedTakeBadge(streak.mergedTakeKey.split('/').pop()))}</span>`
      : '';

    // The same highlight in another copy of the recording (#1584): dimmed and
    // named, but its checkbox stays free for a tick on purpose.
    const repeat = currentSame.repeatOf(streak);
    tr.style.opacity = rowDim(skipped, repeat);
    const repeatBadge = sameHighlightNote(streak, currentSame, isVisibleStreak);
    const handTitle = handTickTitle(currentSame, streak);

    const byHandMark = streak.statusByHand
      ? `<span class="status-by-hand-mark" title="${STRINGS.HIGHLIGHTS.STATUS_BY_HAND_TITLE}" style="margin-left:4px;color:var(--text-subtle);cursor:help;">${STRINGS.HIGHLIGHTS.STATUS_BY_HAND_MARK}</span>`
      : '';

    tr.innerHTML = `
      <td>${rowNum}</td>
      <td>
        <input type="checkbox" class="streak-select-cb" data-index="${streakIdx}" aria-label="${STRINGS.HIGHLIGHTS.rowCheckLabel(rowNum)}" ${streak.selected ? 'checked' : ''} ${skipped ? `disabled title="${STRINGS.HIGHLIGHTS.SKIPPED_CB_TITLE}"` : `title="${escapeHtml(handTitle || STRINGS.HIGHLIGHTS.ROW_CHECK_TITLE)}"`} />
      </td>
      <td>
        <div style="display:flex;align-items:center;gap:4px;${isRangeModified ? 'color:var(--warn-deep);' : ''}">
          <input type="number" class="kr-start-input" min="1" max="${maxKillIdx + 1}"
                 value="${streak.start_index + 1}" style="width:38px;background:var(--surface-inset);color:inherit;border:1px solid var(--border-mid);border-radius:2px;" />
          <span>-</span>
          <input type="number" class="kr-end-input" min="1" max="${maxKillIdx + 1}"
                 value="${streak.end_index + 1}" style="width:38px;background:var(--surface-inset);color:inherit;border:1px solid var(--border-mid);border-radius:2px;" />
          ${isRangeModified ? `<button type="button" class="kr-reset-btn" title="${STRINGS.HIGHLIGHTS.KR_RESET_TITLE}" style="background:transparent;border:1px solid var(--border-accent);border-radius:2px;color:var(--text-subtle);cursor:pointer;">↺</button>` : ''}
        </div>
      </td>
      ${tryCellHtml()}
      <td class="streak-kills"><span style="font-weight: bold;">${streak.kill_count}</span>${flagTagChips(streak)}<div class="same-highlight-slot">${repeatBadge}</div>${partChip}</td>
      <td class="streak-headshots">${headshotsCell(streak)}</td>
      ${showPlayer ? `<td class="streak-player col-wide">${escapeHtml(streak.target_player || '')}</td>` : ''}
      <td class="col-wide">${timeStr}</td>
      <td class="streak-duration col-wide">${durationText(durSecs)}</td>
      <td class="col-stack streak-stack" title="${escapeHtml(timelineText)}">
        ${showPlayer ? `<div class="streak-stack-player" title="${escapeHtml(STRINGS.HIGHLIGHTS.stackedPlayerTitle(streak.target_player || '', timelineText))}">${escapeHtml(streak.target_player || '')}</div>` : ''}
        <div class="streak-stack-when">${STRINGS.HIGHLIGHTS.stackedWhen(timeStr, durationText(durSecs))}</div>
      </td>
      <td>
        <select class="streak-status-select" style="color: ${statusColor}; font-size: 0.85em;">
          ${STRINGS.HIGHLIGHTS.STATUS_OPTIONS.map(s =>
            // Each option in its own colour, not the selected one's (#527).
            `<option value="${s}" style="color: ${colorOfStatus(s)};" ${s === statusLabel ? 'selected' : ''}>${s}</option>`
          ).join('')}
        </select>${byHandMark}${mergedBadge}
      </td>
      <td>
        <input type="text" class="streak-clip-name-input" spellcheck="false" title="${STRINGS.HIGHLIGHTS.CLIP_NAME_INPUT_TITLE}" style="background: var(--surface-inset); color: var(--text-strong); border: 1px solid var(--border-mid); border-radius: 3px; padding: 2px; width: 100%;" />
      </td>
      <td>
        <select class="streak-curation-select" style="font-size: 0.85em;">
          <option value="" ${!streak.curation ? 'selected' : ''}>${STRINGS.HIGHLIGHTS.CURATION_UNREVIEWED}</option>
          <option value="${CURATION.KEEP}" ${streak.curation === CURATION.KEEP ? 'selected' : ''}>${STRINGS.HIGHLIGHTS.CURATION_KEEP}</option>
          <option value="${CURATION.MAYBE}" ${streak.curation === CURATION.MAYBE ? 'selected' : ''}>${STRINGS.HIGHLIGHTS.CURATION_MAYBE}</option>
          <option value="${CURATION.SKIP}" ${skipped ? 'selected' : ''}>${STRINGS.HIGHLIGHTS.CURATION_SKIP}</option>
        </select>
      </td>
      <td>
        <textarea class="streak-notes-input" rows="2" placeholder="${escapeHtml(STRINGS.HIGHLIGHTS.NOTES_PLACEHOLDER)}">${escapeHtml(streak.notes)}</textarea>
      </td>
      <td class="details-cell col-details" title="${escapeHtml(timelineText)}">${escapeHtml(timelineText)}</td>
    `;

    wireTryButtons(tr, part, streak); // Watch in Game and Test Capture (#2113)

    const cb = tr.querySelector('.streak-select-cb');
    tickBoxes.push({ streak, cb });
    cb.addEventListener('click', (e) => shiftTickStreaks(tickBoxes, streak, e, { same: currentSame, afterChange: syncSelectAllHeader }));
    cb.addEventListener('change', (e) => {
      streak.selected = e.target.checked;
      syncSelectAllHeader();
      updatePreviewButtonStates();
      if (currentOnSelectionChange) currentOnSelectionChange();
      if (currentOnDirty) currentOnDirty();
    });

    const startInput = tr.querySelector('.kr-start-input');
    const endInput = tr.querySelector('.kr-end-input');
    startInput.addEventListener('change', () => {
      const v = Math.min(Math.max(parseInt(startInput.value, 10) - 1, 0), streak.end_index);
      streak.start_index = Number.isNaN(v) ? 0 : v;
      updateStreakVisuals(streak);
      renderDetailView(currentDemo, currentDemoIdx);
      if (currentOnSelectionChange) currentOnSelectionChange();
      if (currentOnDirty) currentOnDirty();
    });
    endInput.addEventListener('change', () => {
      const v = Math.max(Math.min(parseInt(endInput.value, 10) - 1, maxKillIdx), streak.start_index);
      streak.end_index = Number.isNaN(v) ? maxKillIdx : v;
      updateStreakVisuals(streak);
      renderDetailView(currentDemo, currentDemoIdx);
      if (currentOnSelectionChange) currentOnSelectionChange();
      if (currentOnDirty) currentOnDirty();
    });

    const resetBtn = tr.querySelector('.kr-reset-btn');
    if (resetBtn) {
      resetBtn.addEventListener('click', () => {
        streak.start_index = 0;
        streak.end_index = maxKillIdx;
        updateStreakVisuals(streak);
        renderDetailView(currentDemo, currentDemoIdx);
        if (currentOnSelectionChange) currentOnSelectionChange();
        if (currentOnDirty) currentOnDirty();
      });
    }

    // "Use on both" (#1584), with the other copy as drawn: asking in the
    // click's own turn would get the lookups from before the change.
    rememberSameNote(tr, repeatBadge);
    const wireSame = () => wireUseOnBoth(tr, { streak, demo: part, conflict: currentSame.conflictOf(streak), stillInQueue: (s) => currentSame.holds(s), onChanged: () => {
      renderDetailView(currentDemo, currentDemoIdx);
      if (currentOnSelectionChange) currentOnSelectionChange();
      if (currentOnDirty) currentOnDirty();
    } });
    wireSame();

    tr.querySelector('.streak-curation-select').addEventListener('change', (e) => {
      setCuration(streak, e.target.value);
      renderDetailView(currentDemo, currentDemoIdx);
      if (currentOnSelectionChange) currentOnSelectionChange();
      if (currentOnDirty) currentOnDirty();
    });

    const statusSelect = tr.querySelector('.streak-status-select');
    // Free in both directions (#105, D9); the mark and the Undo toast are
    // what keep a hand-set status honest.
    const afterStatusChange = () => {
      renderDetailView(currentDemo, currentDemoIdx);
      if (currentOnSelectionChange) currentOnSelectionChange();
      if (currentOnDirty) currentOnDirty();
    };
    statusSelect.addEventListener('change', (e) => {
      const previous = setStatusByHand(streak, e.target.value);
      afterStatusChange();
      showToast(STRINGS.HIGHLIGHTS.statusSetToast(e.target.value), 'info', 6000, {
        action: {
          label: STRINGS.HIGHLIGHTS.UNDO,
          onClick: () => {
            restoreStatus(streak, previous);
            afterStatusChange();
          },
        },
      });
    });

    // #441: the automatic name shows greyed until a typed one replaces it.
    const clipNameInput = tr.querySelector('.streak-clip-name-input');
    clipNameInput.value = streak.clipName || '';
    clipNameInput.placeholder = automaticClipName(part, streak, getClipNameTemplate(), {
      projectTeams: currentGetProjectTeams(),
    }).name;
    clipNameInput.addEventListener('input', (e) => {
      streak.clipName = e.target.value;
    });
    clipNameInput.addEventListener('change', (e) => {
      const typed = e.target.value.trim();
      if (typed) streak.clipName = typed;
      else delete streak.clipName;
      e.target.value = typed;
      refreshClipNamePreview();
      if (currentOnSelectionChange) currentOnSelectionChange();
      if (currentOnDirty) currentOnDirty();
    });

    const notesInput = tr.querySelector('.streak-notes-input');
    notesInput.addEventListener('input', (e) => {
      streak.notes = e.target.value;
    });
    // Master Queue's tracked badge (master_pane.js) depends on whether this
    // streak has a note. Refreshed shortly after typing stops, not per
    // keystroke, so typing doesn't rebuild the whole Master Queue table on
    // every character -- and not only on 'change', which an undo (Ctrl+Z)
    // never fires until blur, leaving the badge stale (#535).
    refreshAfterTyping(notesInput, () => {
      // A typed note is work, so it can make this copy the kept one, or flag
      // it against its other copy: redraw what the lookups drew (the note, the
      // dim, the checkbox tooltip, the header box), not the row, which would
      // take the caret and the textarea's size (#1590).
      if (redrawSameRow(tr, { streak, same: currentSame, isShown: isVisibleStreak, skipped: isSkipped(streak) })) wireSame();
      syncSelectAllHeader();
      if (currentOnSelectionChange) currentOnSelectionChange();
      if (currentOnDirty) currentOnDirty();
    });

    tbody.appendChild(tr);
    captureHistory?.attach(tr, part, streak);
  });

  // Header checkbox tri-state, reflecting only the same visible rows the
  // table just rendered — mirrors master_pane.js's syncSelectAllCheckboxState
  // for the Master Queue's own header checkbox.
  const selectAllHeaderCb = table.querySelector('#detail-select-all-cb');
  if (selectAllHeaderCb) {
    syncSelectAllHeader();
    selectAllHeaderCb.addEventListener('change', (e) => {
      const changed = e.target.checked ? selectAllVisibleStreaks() : deselectAllStreaks();
      // Ticks are saved in the project, so they mark it unsaved as a row's
      // own checkbox does; without this a quiet save (#1346, #1347) wrote
      // them with no "unsaved" shown first.
      if (changed > 0 && currentOnDirty) currentOnDirty();
    });
  }

  if (showPlayer) container.appendChild(playerFilterRow(currentParts.find(listsEveryPlayer)));
  tableWrapper.appendChild(table);
  container.appendChild(tableWrapper);
}

/** The Player filter above an HLTV demo's table: everyone, or one player's
 *  highlights, each with how many they have. */
function playerFilterRow(demo) {
  const players = playersOf(demo);
  const row = document.createElement('div');
  row.className = 'detail-player-filter-row';
  // Sticky: an HLTV table runs to 150+ rows, and the filter is what shortens it.
  row.style.cssText = 'display:flex;align-items:center;gap:6px;margin:4px 0 6px;padding:4px 0;position:sticky;top:0;z-index:2;background:var(--bg-panel);';
  const label = document.createElement('label');
  label.htmlFor = 'detail-player-filter';
  label.textContent = STRINGS.HIGHLIGHTS.PLAYER_FILTER_LABEL;
  const select = document.createElement('select');
  select.id = 'detail-player-filter';
  select.title = STRINGS.HIGHLIGHTS.PLAYER_FILTER_TITLE;
  select.style.cssText = 'padding:3px 6px;font-size:12px;background:var(--surface-inset);color:var(--text-strong);border:1px solid var(--border-mid);border-radius:3px;max-width:260px;';
  const total = players.reduce((n, p) => n + p.count, 0);
  const all = new Option(STRINGS.HIGHLIGHTS.playerFilterAll(total), '');
  select.append(all, ...players.map((p) => new Option(STRINGS.HIGHLIGHTS.playerFilterOption(p.name, p.count), p.name)));
  select.value = players.some((p) => p.name === detailPlayer) ? detailPlayer : '';
  select.addEventListener('change', (e) => {
    detailPlayer = e.target.value || '';
    renderDetailView(currentDemo, currentDemoIdx);
  });
  row.append(label, select);
  return row;
}

