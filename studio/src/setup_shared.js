// setup_shared.js
// What Setup shares with the new look's Clips page (capture_needs.js): the steps that
// aren't done, and how to do each. setup_wiring.js fills it in; it stands apart because
// that file reaches the pages itself (new_ui_switch.js).

const watchers = new Set();

/** setup_wiring.js's `{ missing, valueOf, fix, useForClips, openHlaePage, openAt }`, null
 *  until start-up made it. */
let shared = null;

export const sharedSetup = () => shared;

export function shareSetup(setup) {
  shared = setup;
}

/** What is set was read again. */
export const setupWasRead = () => watchers.forEach((run) => run());

/** `run()` each time it is; the answer stops it. */
export function onSetupRead(run) {
  watchers.add(run);
  return () => watchers.delete(run);
}
