import { switchNavTab } from './nav.js';
import { openAnalyzerDemo } from './analyzer_pane.js';
import { launchDemoPreview, checkEngineProcesses, killEngineProcesses, sendPreviewToRunningGame, takeCaptureStates, locateRenderedVideos, revealInExplorer, logFrontendEvent } from './ipc_bridge.js';
import { isRefusedPreview } from './preview_error.js';
import { closeGameWithOtherSettings } from './running_game_guard.js';
import { showToast } from './toast.js';
import { ensureSteamReady } from './steam_guard.js';
import { setStatusByHand, restoreStatus, isSkipped, setCuration } from './take_index.js';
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
import { playersOf, matchesPlayer } from './detail_player_filter.js';
import { highlightCardHtml } from './highlight_card.js';
import { sameHighlightNote } from './same_highlight_notes.js';
import { leftForHandTick, handTickTitle, wireUseOnBoth, redrawSameRow, rememberSameNote, rowDim, dimCard } from './same_highlight_rows.js';
import { NO_SAME_HIGHLIGHTS } from './queue_same_highlights.js';
import { createCaptureHistory } from './capture_history.js';
import { updateStreakVisuals } from './streak_visuals.js';
import { partChipHtml, groupName } from './queue_group_row.js';
import { previewPartOf } from './demo_groups_logic.js';
import { shiftTickStreaks } from './streak_range_tick.js';
import { detailDamageWarning } from './detail_damage_warning.js';
import { wireTryButtons } from './watch_in_game_cell.js';

let currentDemo = null;
let currentDemoIdx = null;
// The demos whose highlights the pane lists: the selected demo, or every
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
 *  changed since the list was drawn can't send ticks to demos it no longer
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
 *  `currentDemo` — the Select All box's ticked state. Only the cards on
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

/** Deselects every streak in `currentDemo` — the Select All box's
 *  unticked state. Deliberately NOT filtered, unlike selectAllVisibleStreaks.
 *  This is the escape hatch: if anything ever selects a streak the list does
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
      const parts = liveParts();
      let previewDemo = previewPartOf(parts) || currentDemo;
      if (parts.length > 1) {
        logFrontendEvent(STRINGS.DEMO_GROUPS.previewPartLog(previewDemo.name || previewDemo.path, parts.length));
        showToast(STRINGS.DEMO_GROUPS.previewPartToast(previewDemo.name || previewDemo.path), 'info');
      }
      // Disabled while it looks: a file on a sleeping drive can take a while.
      btnLaunchPreview.disabled = true;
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
 * Whether a streak is one of the cards Highlight Details actually shows.
 *
 * Whose highlights `demo.streaks` holds is the scan's decision, the same one
 * the in-game Highlights tab makes (`analysis::highlights`: a POV demo's
 * recorder's, an HLTV demo's everyone's; #247 D18, #573). The list only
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

/** The demos whose highlights are listed: the selected one, or its group's parts. */
export const shownDemos = () => currentParts;

// The new look's, or null for today's (highlights_side.js).
let currentLook = null;

/** Sets the look of Highlight Details and draws it again: `drawn({ demos, name, whole })` runs
 *  after each draw, with the demos listed, what their list is called and whether they are
 *  every part of their half. */
export function setDetailLook(look) {
  currentLook = look;
  if (currentDemo) renderDetailView(currentDemo, currentDemoIdx);
  else tellLook();
}

function tellLook() {
  const view = currentDemo ? currentViewOf(currentDemo) : null;
  currentLook?.drawn({ demos: currentParts, name: view ? groupName(view) : currentDemo?.name, whole: !view || view.parts.length === view.count });
}

export function renderDetailView(demo, selectedDemoIdx) {
  drawDetailView(demo, selectedDemoIdx);
  tellLook();
}

function drawDetailView(demo, selectedDemoIdx) {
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
  // highlights, so each card says whose it is (#247, D18).
  const showPlayer = currentParts.some(listsEveryPlayer);

  const list = document.createElement('div');
  list.id = 'detail-streaks-list';
  list.setAttribute('role', 'list');
  const selectAllBox = document.createElement('input');
  selectAllBox.type = 'checkbox';
  selectAllBox.id = 'detail-select-all-cb';

  // Sequential display numbering is tracked separately from the streak's
  // position in demo.streaks — the Player filter below skips entries,
  // and a card's number must count only the cards drawn (matches dev's
  // `filtered_indices` + `row_idx + 1` behavior), not the raw array index.
  let renderedRowNum = 0;

  // The Select All box's tri-state, over the cards shown. Skip rows can't be
  // ticked, so they don't count toward "all ticked"; nor do rows Select All
  // leaves for a tick by hand (#1584), unless ticked. Run again when a typed
  // note changes which rows those are (#1590).
  const syncSelectAllHeader = () => {
    const visibleStreaks = rows.filter(({ part, streak: s }) => isVisibleStreak(part, s) && !isSkipped(s)
      && (!leftForHandTick(currentSame, s) || s.selected)).map((r) => r.streak);
    const selectedVisible = visibleStreaks.filter(s => s.selected).length;
    selectAllBox.checked = visibleStreaks.length > 0 && selectedVisible === visibleStreaks.length;
    selectAllBox.indeterminate = selectedVisible > 0 && selectedVisible < visibleStreaks.length;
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

    const card = document.createElement('div');
    card.className = 'highlight-card';
    card.setAttribute('role', 'listitem');
    // #44: a Skip card is dimmed, unticked and locked.
    const skipped = isSkipped(streak);
    if (skipped) streak.selected = false;
    const maxKillIdx = Math.max((streak.kills || []).length - 1, 0);

    // The same highlight in another copy of the recording (#1584): dimmed and
    // named, but its checkbox stays free for a tick on purpose.
    dimCard(card, rowDim(skipped, currentSame.repeatOf(streak)));
    const sameNote = sameHighlightNote(streak, currentSame, isVisibleStreak);

    card.innerHTML = highlightCardHtml({
      streak, streakIdx, rowNum: renderedRowNum, skipped, showPlayer, sameNote,
      tickTitle: handTickTitle(currentSame, streak),
      // The demo player's clock; see highlight_time.js (#464).
      timeText: clockFloor(highlightStartSeconds(streak, part.tickrate)),
      durationText: durationText(highlightDurationSeconds(streak, part.tickrate)),
      partChip: groupView ? partChipHtml(part, groupView.numbers[partIdx], groupView.count) : '',
    });

    wireTryButtons(card, part, streak); // Watch in Game and Test Capture (#2113)

    const cb = card.querySelector('.streak-select-cb');
    tickBoxes.push({ streak, cb });
    cb.addEventListener('click', (e) => shiftTickStreaks(tickBoxes, streak, e, { same: currentSame, afterChange: syncSelectAllHeader }));
    cb.addEventListener('change', (e) => {
      streak.selected = e.target.checked;
      syncSelectAllHeader();
      updatePreviewButtonStates();
      if (currentOnSelectionChange) currentOnSelectionChange();
      if (currentOnDirty) currentOnDirty();
    });

    const startInput = card.querySelector('.kr-start-input');
    const endInput = card.querySelector('.kr-end-input');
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

    const resetBtn = card.querySelector('.kr-reset-btn');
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
    rememberSameNote(card, sameNote);
    const wireSame = () => wireUseOnBoth(card, { streak, demo: part, conflict: currentSame.conflictOf(streak), stillInQueue: (s) => currentSame.holds(s), onChanged: () => {
      renderDetailView(currentDemo, currentDemoIdx);
      if (currentOnSelectionChange) currentOnSelectionChange();
      if (currentOnDirty) currentOnDirty();
    } });
    wireSame();

    card.querySelector('.streak-curation-select').addEventListener('change', (e) => {
      setCuration(streak, e.target.value);
      renderDetailView(currentDemo, currentDemoIdx);
      if (currentOnSelectionChange) currentOnSelectionChange();
      if (currentOnDirty) currentOnDirty();
    });

    const statusSelect = card.querySelector('.streak-status-select');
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
    const clipNameInput = card.querySelector('.streak-clip-name-input');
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

    const notesInput = card.querySelector('.streak-notes-input');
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
      // dim, the checkbox tooltip, the Select All box), not the card, which would
      // take the caret and the textarea's size (#1590).
      if (redrawSameRow(card, { streak, same: currentSame, isShown: isVisibleStreak, skipped: isSkipped(streak) })) wireSame();
      syncSelectAllHeader();
      if (currentOnSelectionChange) currentOnSelectionChange();
      if (currentOnDirty) currentOnDirty();
    });

    list.appendChild(card);
    captureHistory?.attach(card, part, streak);
  });

  syncSelectAllHeader();
  selectAllBox.addEventListener('change', (e) => {
    const changed = e.target.checked ? selectAllVisibleStreaks() : deselectAllStreaks();
    // Ticks are saved in the project, so they mark it unsaved as a card's
    // own checkbox does; without this a quiet save (#1346, #1347) wrote
    // them with no "unsaved" shown first.
    if (changed > 0 && currentOnDirty) currentOnDirty();
  });

  container.append(listBar(selectAllBox, showPlayer ? currentParts.find(listsEveryPlayer) : null), list);
}

/** The bar over the cards: Select All, and for an HLTV demo the Player filter.
 *  Sticky: an HLTV demo lists 150+ highlights, and the filter is what
 *  shortens the list. */
function listBar(selectAllBox, hltvDemo) {
  const bar = document.createElement('div');
  bar.className = 'highlight-list-bar';
  const selectAll = document.createElement('label');
  selectAll.title = STRINGS.HIGHLIGHTS.SELECT_ALL_CB_TITLE;
  selectAll.append(selectAllBox, STRINGS.HIGHLIGHTS.SELECT_ALL_LABEL);
  bar.append(selectAll);
  if (hltvDemo) bar.append(...playerFilter(hltvDemo));
  return bar;
}

/** An HLTV demo's Player filter, its label and its box: everyone, or one
 *  player's highlights, each with how many they have. */
function playerFilter(demo) {
  const players = playersOf(demo);
  const label = document.createElement('label');
  label.htmlFor = 'detail-player-filter';
  label.textContent = STRINGS.HIGHLIGHTS.PLAYER_FILTER_LABEL;
  const select = document.createElement('select');
  select.id = 'detail-player-filter';
  select.title = STRINGS.HIGHLIGHTS.PLAYER_FILTER_TITLE;
  const total = players.reduce((n, p) => n + p.count, 0);
  const all = new Option(STRINGS.HIGHLIGHTS.playerFilterAll(total), '');
  select.append(all, ...players.map((p) => new Option(STRINGS.HIGHLIGHTS.playerFilterOption(p.name, p.count), p.name)));
  select.value = players.some((p) => p.name === detailPlayer) ? detailPlayer : '';
  select.addEventListener('change', (e) => {
    detailPlayer = e.target.value || '';
    renderDetailView(currentDemo, currentDemoIdx);
  });
  return [label, select];
}

