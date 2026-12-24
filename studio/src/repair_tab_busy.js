// repair_tab_busy.js
// The Damaged Demos tab's two panes share one Find button and the same
// files: repair_pane.js (damaged demos) and p47_convert_pane.js (protocol-47
// demos, converted in place, #1553). Each says here when it is busy (a scan
// reading the folder, a repair writing, a convert renaming), so neither
// re-enables the shared Find, nor starts work on the folder, while the other
// still runs. Pure, so it can be tested on its own.

const busy = new Map();
const listeners = new Set();

/** Says whether the pane `who` is busy; tells every listener on a change. */
export function setRepairTabBusy(who, on) {
  if ((busy.get(who) || false) === Boolean(on)) return;
  busy.set(who, Boolean(on));
  listeners.forEach((fn) => fn());
}

/** Whether a pane other than `who` is busy. */
export function isOtherPaneBusy(who) {
  return [...busy].some(([pane, on]) => on && pane !== who);
}

/** Calls `fn` whenever a pane's busy state changes. */
export function onRepairTabBusyChange(fn) {
  listeners.add(fn);
  return () => listeners.delete(fn);
}
