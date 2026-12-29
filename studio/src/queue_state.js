// The demo queue's list and which demo is selected (#1106). main.js used to
// hold both and every rule that changes them; this owns them, and the pieces
// that draw (the master list, the detail view) are handed in so the rules can
// be tested on their own.

import { getCheckedDemoPaths, setCheckedDemoPaths } from './master_pane.js';

/**
 * @param {object} deps
 * @param {(demos: object[], selectedIdx: number|null, onSelect?: Function) => void} deps.renderList
 *   Draws the Master Queue; `onSelect` is the row-click handler.
 * @param {(demo: object|null, idx: number|null) => void} deps.renderDetail
 * @param {() => void} deps.clearChecked   Unticks every row's checkbox.
 * @param {{ get: () => string[], set: (paths: string[]) => void }} [deps.checkedRows]
 *   The paths of the ticked rows (master_pane.js).
 * @param {() => void} deps.resetMapWarnings
 * @param {(demoPaths: string[]) => void} deps.keepMapWarningsFor  Keeps the
 *   map banner to these demos (map_warnings.js).
 * @param {(demos: object[]) => void} deps.updateFooter
 * @param {() => void} deps.markDirty      The project has unsaved changes.
 * @param {() => void} [deps.afterLoad]    Runs once a project's demos are in.
 */
export function createQueueState({
  renderList, renderDetail, clearChecked, resetMapWarnings, keepMapWarningsFor, updateFooter, markDirty, afterLoad,
  checkedRows = { get: getCheckedDemoPaths, set: setCheckedDemoPaths },
}) {
  let demos = [];
  let selectedIdx = null;

  const getDemos = () => demos;
  const getSelectedIdx = () => selectedIdx;
  const setSelectedIdx = (idx) => { selectedIdx = idx; };
  const selectedDemo = () => (selectedIdx !== null ? demos[selectedIdx] : null) || null;

  // The map banner is about demos in the queue (#2007): each problem keeps
  // only the demos still here, and with the queue empty there is nothing left
  // for it to be about.
  function followMapWarnings() {
    if (demos.length === 0) resetMapWarnings();
    else keepMapWarningsFor(demos.map((d) => d.path));
  }

  // ── Shared "a demo row was selected" handler ────────────────────────────────
  // Extracted so every renderList call site behaves identically —
  // renderMasterList persists whichever callback it was last given
  // (master_pane.js's currentOnSelectDemo) as the fallback for re-renders
  // that don't pass one, so an inline callback that drifted from this one
  // would apply inconsistently depending on which code path rendered last.
  function select(demo, idx) {
    selectedIdx = idx;
    renderDetail(demo, selectedIdx);
  }

  // Opens `demo`'s row from elsewhere than the list, when it is still in the queue.
  function open(demo) {
    const idx = demos.indexOf(demo);
    if (idx < 0) return;
    select(demo, idx);
    renderQueue();
  }

  // Redraws the selected demo's details, when one is selected.
  function redrawSelected() {
    if (selectedIdx !== null && demos[selectedIdx]) renderDetail(demos[selectedIdx], selectedIdx);
  }

  // Redraws the Master Queue with the current selection highlighted.
  function renderQueue() {
    renderList(demos, selectedIdx);
  }

  // Redraws the Master Queue, and the details when they show one of `changed`
  // (`shown`: detail_pane.js's shownDemos). A redraw takes the caret out of a
  // note being typed, so not for other demos.
  function redrawDemos(changed, shown) {
    renderQueue();
    if (shown.some((d) => changed.includes(d))) redrawSelected();
  }

  // A project's demos replace the queue; the first one is selected.
  function load(newDemos) {
    demos = newDemos;
    selectedIdx = demos.length > 0 ? 0 : null;
    renderList(demos, selectedIdx, select);
    if (demos.length > 0) {
      select(demos[0], selectedIdx);
    }
    updateFooter(demos);
    followMapWarnings();
    afterLoad?.();
  }

  // The queue drew again after demos were relocated or re-scanned in place;
  // when `changed`, the selected demo's details follow and the project is dirty.
  function refreshAfterRelocation(changed) {
    renderList(demos, selectedIdx, select);
    if (!changed) return;
    if (selectedIdx != null && demos[selectedIdx]) {
      select(demos[selectedIdx], selectedIdx);
    }
    markDirty();
  }

  // Delete callback: remove a demo from the active scan list and re-render.
  // Called by master_pane.js when the 🗑 button is clicked on a row. Returns
  // the new selectedDemoIdx so the caller's own renderMasterList call can
  // pass it through for the row-highlight — master_pane.js doesn't otherwise
  // know this file's selectedDemoIdx, and previously always re-rendered with
  // no selection at all (visually dropping the highlight) even when the
  // deleted row wasn't the selected one and the selection should have held.
  function remove(deletedOriginalIdx, updatedDemos) {
    demos = updatedDemos;
    markDirty();
    // If the deleted demo was the selected one, clear the detail view.
    if (selectedIdx === deletedOriginalIdx) {
      selectedIdx = demos.length > 0 ? 0 : null;
      if (selectedIdx !== null) {
        renderDetail(demos[0], selectedIdx);
      } else {
        renderDetail(null, null);
      }
    } else if (selectedIdx !== null) {
      // Shift selection index down if a demo above it was removed.
      if (selectedIdx > deletedOriginalIdx) selectedIdx -= 1;
      // The selected demo's details may list the removed one: a part of
      // its demo group (#1646).
      renderDetail(demos[selectedIdx], selectedIdx);
    }
    updateFooter(demos);
    followMapWarnings();
    return selectedIdx;
  }

  // The ticks of the demos still in the queue stay, for Review or Clear
  // Selected: the others left, whether the list draws a row or a search
  // hides them all. Cleared first, which also resets the select-all box.
  function keepTicksInQueue() {
    const queued = new Set(demos.map((d) => d.path));
    const kept = checkedRows.get().filter((path) => queued.has(path));
    clearChecked();
    checkedRows.set(kept);
  }

  // Shared by the three Clear actions, New Project, a Split's or Repair's
  // swap and the covered demos leaving: swaps the scanned-demo list and
  // re-renders both the queue and the detail view.
  //
  // Selection is preserved by object identity, not just reset to row 0:
  // Clear Untracked/Selected/All can all leave the previously-selected demo
  // still in the queue (it just wasn't the one removed), and jumping the
  // selection to whatever's now first is jarring — you were looking at one
  // demo's highlights and suddenly a different one's are shown. Only falls
  // back to row 0 (or nothing) when the selected demo was actually the one
  // that got removed.
  function replace(newDemos) {
    const previouslySelectedDemo = selectedIdx !== null ? demos[selectedIdx] : null;
    demos = newDemos;
    markDirty();
    const preservedIdx = previouslySelectedDemo ? demos.indexOf(previouslySelectedDemo) : -1;
    selectedIdx = preservedIdx !== -1 ? preservedIdx : (demos.length > 0 ? 0 : null);
    keepTicksInQueue();
    updateFooter(demos);
    renderList(demos, selectedIdx);
    renderDetail(selectedIdx !== null ? demos[selectedIdx] : null, selectedIdx);
    followMapWarnings();
  }

  return {
    getDemos, getSelectedIdx, setSelectedIdx, selectedDemo,
    select, open, redrawSelected, renderQueue, redrawDemos, load, refreshAfterRelocation, remove, replace,
  };
}
