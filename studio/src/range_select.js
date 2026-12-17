// range_select.js
// Shift-click a checkbox to tick or untick every row between it and the last
// one clicked (#2064), as in most Windows apps. One helper for both lists
// that have row checkboxes: the Master Demo Queue (master_pane.js) and
// Highlight Details (detail_pane.js). It only works out which rows the click
// covers; the caller owns the rows and what a tick means.
//
// `order` is the rows' keys in the order they are drawn right now (current
// sort, grouping and filters, so a hidden row is not in it and is never
// touched). A row's key is anything that stays the same across redraws: a
// demo's path, a highlight object.

/** A range selector with its own anchor (the row last clicked). */
export function createRangeSelect() {
  let anchor;
  return {
    /**
     * Registers a click on `key` and returns the keys it covers, in order.
     * A plain click, a shift-click with no anchor, and a shift-click whose
     * anchor is no longer drawn (removed, filtered out, another demo's
     * list) cover just `key`. Every click makes `key` the new anchor.
     */
    pick(order, key, shift) {
      const from = anchor === undefined ? -1 : order.indexOf(anchor);
      const to = order.indexOf(key);
      anchor = key;
      if (!shift || from === -1 || to === -1) return [key];
      return order.slice(Math.min(from, to), Math.max(from, to) + 1);
    },
  };
}
