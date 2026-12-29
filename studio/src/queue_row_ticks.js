// queue_row_ticks.js
// The Master Demo Queue's tick boxes beyond a single row's own (#2064,
// #2063): Shift-click over a range of rows, a group heading's box, and a
// demo group row's box. Each ticks a set of demos and then updates the boxes
// already on screen in place: the list is never redrawn, so the highlighted
// row, the Tracked only demo and the keyboard focus stay where they were,
// and a range over thousands of rows costs a pass over the boxes, not a
// redraw.

import { createRangeSelect } from './range_select.js';
import { checkState } from './queue_group_row.js';
import { logFrontendEvent } from './ipc_bridge.js';

/**
 * `checkedPaths` is the queue's Set of ticked demo paths; `afterChange()`
 * runs once the boxes were updated (the header's Select All, the heading
 * boxes and Clear Selected work their own state out there).
 */
export function createQueueRowTicks({ checkedPaths, afterChange }) {
  const range = createRangeSelect();
  // The demos' paths in the order the last draw showed them, each row's
  // box, and each folded group row's box with the parts it ticks.
  let order = [];
  const rowBoxes = new Map();
  const groupBoxes = [];

  function setTicked(paths, ticked) {
    paths.forEach((p) => (ticked ? checkedPaths.add(p) : checkedPaths.delete(p)));
  }

  /** Puts every drawn group row's box in line with its parts' ticks. */
  function refreshGroups() {
    groupBoxes.forEach(({ cb, parts }) => {
      const state = checkState(parts, (d) => checkedPaths.has(d.path));
      cb.checked = state === 'all';
      cb.indeterminate = state === 'some';
    });
  }

  /** Puts every drawn row and group box in line with `checkedPaths`. */
  function refreshBoxes() {
    rowBoxes.forEach((cb, path) => {
      cb.checked = checkedPaths.has(path);
    });
    refreshGroups();
  }

  /** The parts a folded group row stands for, when `path` is one of them. */
  function partsOfFoldedGroup(path) {
    if (rowBoxes.has(path)) return null;
    const group = groupBoxes.find(({ parts }) => parts.some((d) => d.path === path));
    return group ? group.parts.map((d) => d.path) : null;
  }

  return {
    /** A redraw starts: `paths` are the demos in the order it shows them. */
    startDraw(paths) {
      order = paths;
      rowBoxes.clear();
      groupBoxes.length = 0;
    },
    addRow(path, cb) {
      rowBoxes.set(path, cb);
    },
    addGroup(cb, parts) {
      groupBoxes.push({ cb, parts });
    },
    /** A row's own box changed (its `checkedPaths` entry is already set). */
    rowChanged() {
      refreshGroups();
      afterChange();
    },
    /**
     * A click on a row's box. With Shift held every demo between it and the
     * last one clicked takes the box's new state; `logLine(count, ticked)`
     * is the activity log's line.
     */
    clickRow(path, e, logLine) {
      const paths = range.pick(order, path, e.shiftKey, partsOfFoldedGroup);
      if (paths.length < 2) return;
      this.tickPaths(paths, e.target.checked, logLine);
    },
    /**
     * A heading's or a folded group row's box: ticks `paths` and makes them
     * the start of the next Shift-click (#2064).
     */
    tickGroup(paths, ticked, logLine) {
      this.tickPaths(paths, ticked, logLine);
      range.anchorOn(paths);
    },
    /** `checkedPaths` changed out there: puts every drawn box in line with it. */
    refresh() {
      refreshBoxes();
      afterChange();
    },
    /** Select All and Clear Selected: the next Shift-click acts as a plain click. */
    forgetAnchor() {
      range.reset();
    },
    /** Ticks `paths` (Select All's box, or what the two above call); `logLine(count, ticked)` is optional. */
    tickPaths(paths, ticked, logLine) {
      setTicked(paths, ticked);
      if (logLine) logFrontendEvent(logLine(paths.length, ticked));
      refreshBoxes();
      afterChange();
    },
  };
}
