// outside_copies.js
// Asks the backend which other copies of the project's demos are on this PC (#1584,
// native::known_demos) and keeps the answers while a list is drawn over and over. A demo
// on the list is only looked up; an open one also has its start read when Studio doesn't
// know it yet. Only the new look says any of it: nothing is asked until it asks.

import { otherDemoCopies } from './ipc_bridge.js';
import { betterOutside } from './outside_copy.js';
import { lengthSecs } from './demos_page_logic.js';
import { scanIsCurrent } from './scan_version.js';

/** `demo`'s row as the backend's ProjectDemo. */
function projectDemo(demo) {
  const base = { path: demo.path, fileKey: demo.file_key ?? null, modifiedUnixSecs: demo.modified_unix_secs ?? null };
  if (!scanIsCurrent(demo)) return base;
  return {
    ...base,
    scan: {
      lengthSecs: lengthSecs([demo]), maps: demo.signon_maps || [], damaged: !!demo.damage,
      noCameraData: demo.no_camera_data === true, stalls: demo.stall_stop_secs > 0,
    },
  };
}

/**
 * @param {object} app  getDemos() the queue. `ask` and `target` (whose focus event says that
 *   a drive may have been plugged in) are for tests.
 */
export function createOutsideCopies({ getDemos, ask = otherDemoCopies, target = window }) {
  // Each demo object's copies as last answered; a rescan makes a new object.
  const answers = new WeakMap();
  // Those being asked about, and of them the ones this turn gathers.
  const asking = new WeakSet();
  let gathered = [];
  let open = [];
  const listeners = new Set();

  /** The better copy outside the project, as far as is known now (betterOutside's), or null. */
  function known(demo) {
    const copies = answers.get(demo);
    return copies?.length ? betterOutside(demo, copies, getDemos().map((d) => d.path)) : null;
  }

  async function askAbout(demos, readStarts) {
    demos.forEach((demo) => asking.add(demo));
    const found = await ask(demos.map(projectDemo), readStarts);
    demos.forEach((demo) => asking.delete(demo));
    const said = (demo) => JSON.stringify(known(demo));
    const changed = demos.filter((demo, i) => {
      const before = said(demo);
      // Not answered: as if there were none, until it is opened.
      answers.set(demo, found?.[i] ?? []);
      return said(demo) !== before;
    });
    if (changed.length > 0) listeners.forEach((listener) => listener());
  }

  // A list's demos all in one go, once the turn that draws it is over.
  function askSoon(demo) {
    asking.add(demo);
    if (gathered.length === 0) {
      queueMicrotask(() => {
        const demos = gathered;
        gathered = [];
        askAbout(demos, false);
      });
    }
    gathered.push(demo);
  }

  // A drive that wasn't there may be now.
  target.addEventListener('focus', () => {
    const again = getDemos().filter((demo) => answers.get(demo)?.some((copy) => copy.driveGone));
    if (again.length > 0) askAbout(again, false);
  });

  return {
    /** The better copy of `demo` that Studio knows of, or null; asks when it hasn't yet. */
    betterOf(demo) {
      if (!answers.has(demo) && !asking.has(demo)) askSoon(demo);
      return known(demo);
    },
    /** `demos` are the open ones: asked again as they are opened, their starts read when
     *  Studio doesn't know them yet. */
    opened(demos) {
      if (demos.length === open.length && demos.every((demo, i) => demo === open[i])) return;
      open = [...demos];
      if (open.length > 0) askAbout(open, true);
    },
    askAgain: (demo) => askAbout([demo], true),
    /** Calls `listener` when an answer changed; returns what stops that. */
    onChange(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}
