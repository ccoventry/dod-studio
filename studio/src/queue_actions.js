// queue_actions.js
// The Master Demo Queue's Clear Untracked / Selected / All, a group heading's Remove, and the shared
// "tracked work at risk" modal they and the row delete button ask through.
// Moved out of main.js (#683), which owns the queue: it's reassigned there,
// so it's reached through getDemos() rather than held.

import { logFrontendEvent } from './ipc_bridge.js';
import { isDemoTracked } from './take_index.js';
import { refuseBusyDemos } from './queue_demo_jobs.js';
import { getCheckedDemoPaths, setCheckedDemoPaths, getVisibleDemos } from './master_pane.js';
import { returnDialogFocus, takeDialogFocus } from './dialog_focus.js';
import { isDialogAbove, themedConfirm } from './themed_confirm.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

/**
 * @param {object} app  What this needs from main.js:
 *   getDemos() the queue, replaceDemos(demos) main.js's replaceScannedDemos,
 *   saveProjectSession() for the modal's Save Session First, and
 *   saveTargetLine() the line saying which project file that writes.
 */
export function createQueueActions({ getDemos, replaceDemos, saveProjectSession, saveTargetLine }) {
  // No default: a missing wire would show the Clear prompt with no line and
  // no test would notice (#1747).
  if (typeof saveTargetLine !== 'function') throw new Error('createQueueActions needs saveTargetLine()');
  // One-line callout appended to Clear actions' toasts/summaries whenever an
  // active search filter narrowed what got acted on, so "Clear All" (etc.)
  // doesn't silently do less than its name implies without the user noticing.
  function filterScopeNote(visibleCount, totalCount) {
    return visibleCount < totalCount
      ? STRINGS.MAIN.filterScopeNote(visibleCount, totalCount)
      : '';
  }

  // Clear Untracked — removes only demos with no tracked work (isDemoTracked).
  // Scoped to the currently search-filtered demos, matching the select-all
  // checkbox — a demo hidden by the search box is left untouched no matter
  // its status.
  const clearUntrackedBtn = document.querySelector('#clear-untracked-btn');
  if (clearUntrackedBtn) {
    clearUntrackedBtn.addEventListener('click', () => {
      if (getDemos().length === 0) {
        showToast(STRINGS.MAIN.QUEUE_ALREADY_EMPTY, 'info');
        return;
      }
      const visible = getVisibleDemos();
      if (visible.length === 0) {
        showToast(STRINGS.MAIN.NO_DEMOS_MATCH_SEARCH, 'info');
        return;
      }
      const trackedVisibleCount = visible.filter(isDemoTracked).length;
      const untracked = visible.filter((d) => !isDemoTracked(d));
      if (untracked.length === 0) {
        showToast(STRINGS.MAIN.NOTHING_TRACKED_TO_CLEAR, 'info');
        return;
      }
      // A demo being split or repaired stays, and a toast says so (#2137).
      const untrackedVisible = new Set(refuseBusyDemos(untracked).map((d) => d.path));
      if (untrackedVisible.size === 0) return;
      const totalCount = getDemos().length;
      const removedNames = getDemos().filter((d) => untrackedVisible.has(d.path)).map((d) => d.name || d.path);
      replaceDemos(getDemos().filter((d) => !untrackedVisible.has(d.path)));
      // "Kept N with tracked work" only ever refers to visible demos that
      // were actually evaluated and found tracked — never demos hidden by
      // the search filter, which weren't touched for a completely different
      // reason and would otherwise get mislabeled as "kept ... tracked".
      const keptNote = trackedVisibleCount > 0 ? STRINGS.MAIN.keptWithTrackedWork(trackedVisibleCount) : '';
      const scopeNote = filterScopeNote(visible.length, totalCount);
      showToast(
        STRINGS.MAIN.removedUntrackedToast(untrackedVisible.size, keptNote, scopeNote),
        'success'
      );
      logFrontendEvent(STRINGS.MAIN.clearUntrackedLog(untrackedVisible.size, keptNote, scopeNote, removedNames.join(', ')));
    });
  }

  // Shared "tracked work at risk" confirmation modal — a pure yes/no
  // primitive (with an optional Save-First detour), awaited by every caller
  // that needs to warn before removing tracked demos: Clear Selected, Clear
  // All, and the row-level delete button (master_pane.js, via
  // requestTrackedDeleteConfirm below). It does NOT perform the removal
  // itself — Clear All/Selected replace the whole scanned-demo list, while
  // the row delete button needs to preserve its own selection-shift logic
  // instead, so "how to remove" stays with each caller; the modal only
  // answers "should we." Resolves `false` on Cancel, `'confirm'` on Confirm,
  // `'save-first'` once a save actually succeeded — the last two are both
  // truthy but let callers word their success toast accordingly.
  let pendingConfirmResolve = null;
  const clearAllModal = document.querySelector('#clear-all-modal');

  function requestTrackedClearConfirmation(targets, { title, verb, filterNote, confirmLabel }) {
    const trackedCount = targets.filter(isDemoTracked).length;
    const titleEl = document.querySelector('#clear-all-title');
    if (titleEl) titleEl.textContent = title;
    const confirmBtnEl = document.querySelector('#clear-all-confirm-btn');
    if (confirmBtnEl) confirmBtnEl.textContent = confirmLabel || STRINGS.MAIN.CLEAR_ANYWAY_DEFAULT;
    const summaryEl = document.querySelector('#clear-all-summary');
    if (summaryEl) {
      summaryEl.textContent = (trackedCount > 0
        ? STRINGS.MAIN.clearSummaryTracked(verb, targets.length, trackedCount)
        : STRINGS.MAIN.clearSummaryUntracked(verb, targets.length)
      ) + (filterNote || '');
    }
    // Save Session First writes the open project, so it says which (#1747).
    const targetEl = document.querySelector('#clear-all-target');
    if (targetEl) targetEl.textContent = saveTargetLine();
    // A question this one replaces is answered No, so its caller goes on.
    pendingConfirmResolve?.(false);
    const answer = new Promise(resolve => { pendingConfirmResolve = resolve; });
    if (clearAllModal) {
      clearAllModal.style.display = 'flex';
      // Capturing, so the window beneath (Needs attention) doesn't close on
      // the same key. Added once however many questions replace each other.
      globalThis.window?.addEventListener('keydown', cancelOnEscape, true);
      takeDialogFocus(clearAllModal);
    }
    return answer;
  }

  /** Esc answers Cancel, as on the themed confirm (#2418), unless a dialog
   *  drawn over this one is open: the key is that one's. A held Esc's repeats
   *  are not this one's either: the first press closed a box above it. */
  function cancelOnEscape(e) {
    if (e.key !== 'Escape' || e.repeat || !pendingConfirmResolve || isDialogAbove(clearAllModal)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    answerTrackedClear(false);
  }

  function answerTrackedClear(answer) {
    globalThis.window?.removeEventListener('keydown', cancelOnEscape, true);
    clearAllModal.style.display = 'none';
    returnDialogFocus(clearAllModal);
    pendingConfirmResolve?.(answer);
    pendingConfirmResolve = null;
  }

  if (clearAllModal) {
    document.querySelector('#clear-all-cancel-btn')?.addEventListener('click', () => answerTrackedClear(false));
    document.querySelector('#clear-all-confirm-btn')?.addEventListener('click', () => answerTrackedClear('confirm'));
    document.querySelector('#clear-all-save-first-btn')?.addEventListener('click', async () => {
      // Saves the whole current queue (not just whatever's about to be
      // removed) — the point is that everything at risk is still
      // recoverable from the saved file afterward, whether this is a
      // single tracked delete, Clear Selected, or Clear All.
      const asked = pendingConfirmResolve;
      const saved = await saveProjectSession();
      if (!saved) return; // leave the modal open — nothing was lost yet
      if (pendingConfirmResolve !== asked) return; // cancelled while it saved
      answerTrackedClear('save-first');
    });
  }

  /**
   * Asks to remove `demos` and does it: through the shared modal when any has
   * tracked work, else a plain `question(count)`. One being split or repaired
   * stays, and a toast says so (#2137): looked for again after the answer, as
   * Split all or Repair all may have started one meanwhile.
   * @returns {Promise<{ removed: Array, savedFirst: boolean } | null>}  null when nothing was removed
   */
  async function removeAfterAsking(demos, { title, note = '', anyway, question }) {
    let targets = refuseBusyDemos(demos);
    if (targets.length === 0) return null;
    let savedFirst = false;
    if (targets.some(isDemoTracked)) {
      const outcome = await requestTrackedClearConfirmation(targets, { title, verb: STRINGS.MAIN.VERB_REMOVES, filterNote: note, confirmLabel: anyway });
      if (!outcome) return null;
      savedFirst = outcome === 'save-first';
    } else if (!(await themedConfirm(question(targets.length), { title, destructive: true }))) {
      return null;
    }
    targets = refuseBusyDemos(targets);
    if (targets.length === 0) return null;
    const gone = new Set(targets.map((d) => d.path));
    replaceDemos(getDemos().filter((d) => !gone.has(d.path)));
    return { removed: targets, savedFirst };
  }

  const savedNoteOf = (savedFirst) => (savedFirst ? STRINGS.MAIN.SAVED_SESSION_FIRST_NOTE : '');
  const namesOf = (demos) => demos.map((d) => d.name || d.path).join(', ');

  /** Ticks again what a removal left of `ticked`: replaceDemos() unticks everything. */
  function keepTicks(ticked, removed) {
    const gone = new Set(removed.map((d) => d.path));
    const left = [...ticked].filter((path) => !gone.has(path));
    if (left.length > 0) setCheckedDemoPaths(left);
  }

  /** Removes the demos at `paths`, those under a group's `heading`, once asked (queue_heading_menu.js). */
  async function removeUnderHeading(paths, heading) {
    const under = new Set(paths);
    const ticked = getCheckedDemoPaths();
    const outcome = await removeAfterAsking(getDemos().filter((d) => under.has(d.path)), {
      title: STRINGS.MAIN.REMOVE_GROUP_TITLE,
      anyway: STRINGS.MAIN.REMOVE_GROUP_ANYWAY,
      question: (count) => STRINGS.MAIN.removeGroupConfirm(count, heading),
    });
    if (!outcome) return;
    const { removed, savedFirst } = outcome;
    keepTicks(ticked, removed);
    showToast(STRINGS.MAIN.removedSelectedToast(savedFirst, removed.length, ''), 'success');
    logFrontendEvent(STRINGS.MAIN.removeGroupLog(removed.length, savedNoteOf(savedFirst), heading, namesOf(removed)));
  }

  // Clear Selected — removes checked rows regardless of status, same in
  // both modes (the user explicitly checked them). Whenever any checked
  // demo is tracked, escalate from a plain confirm() to the shared modal.
  // Scoped to visible rows too: a row checked, then hidden by a later
  // search, is left in the queue AND stays checked — the action never saw
  // it, so it shouldn't lose that selection just because clearCheckedPaths()
  // (inside replaceScannedDemos) resets everything by default.
  const clearSelectedBtn = document.querySelector('#clear-selected-btn');
  if (clearSelectedBtn) {
    clearSelectedBtn.addEventListener('click', async () => {
      const checkedPaths = new Set(getCheckedDemoPaths());
      if (checkedPaths.size === 0) {
        showToast(STRINGS.MAIN.NO_DEMOS_SELECTED, 'info');
        return;
      }
      const visiblePaths = new Set(getVisibleDemos().map((d) => d.path));
      const visibleTicked = getDemos().filter(d => checkedPaths.has(d.path) && visiblePaths.has(d.path));
      if (visibleTicked.length === 0) {
        showToast(STRINGS.MAIN.allSelectedHiddenToast(checkedPaths.size), 'info');
        return;
      }
      // Counted before the busy ones are held back: those are visible, and
      // the refusal's toast names them, not the search filter's note (#2137).
      const hiddenCheckedCount = checkedPaths.size - visibleTicked.length;
      const hiddenNote = hiddenCheckedCount > 0
        ? STRINGS.MAIN.hiddenCheckedNote(hiddenCheckedCount)
        : '';
      const outcome = await removeAfterAsking(visibleTicked, {
        title: STRINGS.MAIN.CLEAR_SELECTED_TITLE,
        note: hiddenNote,
        anyway: STRINGS.MAIN.CLEAR_SELECTED_ANYWAY,
        question: (count) => STRINGS.MAIN.removeSelectedConfirm(count, hiddenNote),
      });
      if (!outcome) return;
      const { removed, savedFirst } = outcome;
      // Rows the action never touched keep their ticks: checked, but hidden by
      // the search filter, or kept while a Split or Repair of them runs.
      keepTicks(checkedPaths, removed);
      showToast(STRINGS.MAIN.removedSelectedToast(savedFirst, removed.length, hiddenNote), 'success');
      logFrontendEvent(STRINGS.MAIN.clearSelectedLog(removed.length, savedNoteOf(savedFirst), hiddenNote, namesOf(removed)));
    });
  }

  // Clear All — escalates to the shared modal (enumerating what would be
  // lost, offering to save first) whenever something tracked is actually at
  // risk, same threshold as Clear Selected/row delete. Also scoped to the
  // search filter, same as the other two Clear actions — "All" means "all
  // visible," with an explicit callout whenever that's fewer than the full
  // queue, so it never silently does less than its name implies.
  const clearAllBtn = document.querySelector('#clear-all-btn');
  if (clearAllBtn) {
    clearAllBtn.addEventListener('click', async () => {
      if (getDemos().length === 0) {
        showToast(STRINGS.MAIN.QUEUE_ALREADY_EMPTY, 'info');
        return;
      }
      const visible = getVisibleDemos();
      if (visible.length === 0) {
        showToast(STRINGS.MAIN.NO_DEMOS_MATCH_SEARCH, 'info');
        return;
      }
      const note = filterScopeNote(visible.length, getDemos().length);
      const outcome = await removeAfterAsking(visible, {
        title: STRINGS.MAIN.CLEAR_ALL_TITLE,
        note,
        anyway: STRINGS.MAIN.CLEAR_ALL_ANYWAY,
        question: (count) => STRINGS.MAIN.removeAllConfirm(count, note),
      });
      if (!outcome) return;
      const { removed, savedFirst } = outcome;
      showToast(STRINGS.MAIN.clearedAllToast(savedFirst, removed.length, note), 'success');
      logFrontendEvent(STRINGS.MAIN.clearAllLog(removed.length, savedNoteOf(savedFirst), note, namesOf(removed)));
    });
  }

  // Single-row tracked delete (master_pane.js's 🗑 button) reuses the same
  // modal via this thin wrapper, so a tracked demo gets the exact same
  // Save-First affordance as Clear Selected/All instead of a lesser plain
  // confirm() just because it's one row. Returns whether the caller should
  // proceed — master_pane.js still owns the actual splice + selection-shift
  // logic, since that's specific to a single-row delete.
  async function requestTrackedDeleteConfirm(demo) {
    const outcome = await requestTrackedClearConfirmation([demo], { title: STRINGS.MAIN.REMOVE_TRACKED_DEMO_TITLE, verb: STRINGS.MAIN.VERB_REMOVES, confirmLabel: STRINGS.MAIN.REMOVE_ANYWAY });
    return !!outcome;
  }

  return { requestTrackedClearConfirmation, requestTrackedDeleteConfirm, removeUnderHeading };
}
