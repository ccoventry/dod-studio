// outside_copies.js
// Asks the backend which other copies of the project's demos are on this PC (#1584,
// native::known_demos) and keeps the answers while a list is drawn over and over. A demo
// on the list is only looked up; for one that was opened the backend also reads what it
// has to. Only the new look says any of it: nothing is asked until it asks.

import { otherDemoCopies } from './ipc_bridge.js';
import { betterOutside } from './outside_copy.js';
import { lengthSecs } from './demos_page_logic.js';
import { pathKey } from './path_display.js';
import { scanIsCurrent } from './scan_version.js';

/** `demo`'s row as the backend's ProjectDemo. */
function projectDemo(demo) {
  const base = { path: demo.path, fileKey: demo.file_key ?? null, modifiedUnixSecs: demo.modified_unix_secs ?? null };
  if (!scanIsCurrent(demo)) return base;
  return {
    ...base,
    scan: {
      lengthSecs: lengthSecs([demo]), maps: demo.signon_maps || [], damaged: !!demo.damage,
      noCameraData: demo.no_camera_data === true, stalls: demo.stall_stop_secs > 0, isHltv: demo.is_pov === false,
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
  // Those answered as open ones since Studio started: asked about as such from then on, and
  // what comes back for the list, which knows less, no longer counts for them.
  const answeredOpen = new WeakSet();
  const listeners = new Set();
  // Copies that a scan showed to be no better than their demo, by its object: not said
  // again while Studio is open.
  const refused = new WeakMap();
  // betterOutside's answers and what they went by. Every card of a draw asks, and each
  // mark draws the list again.
  let known = { shape: [], paths: new Set(), better: new WeakMap() };
  // Checked once a turn, as the queue changes between turns, or with its list of demos.
  let checked = null;

  function answersNow() {
    const demos = getDemos();
    if (checked === demos) return known;
    checked = demos;
    queueMicrotask(() => { checked = null; });
    const shape = demos.flatMap((d) => [d, d.path, d.missing, d.damage, d.playback_frames]);
    if (shape.length !== known.shape.length || shape.some((x, i) => x !== known.shape[i])) {
      known = { shape, paths: new Set(demos.map((d) => pathKey(d.path))), better: new WeakMap() };
    }
    return known;
  }

  /** The better copy outside the project, as far as is known now (betterOutside's), or null. */
  function betterKnown(demo) {
    const copies = answers.get(demo);
    if (!copies?.length) return null;
    const { paths, better } = answersNow();
    if (!better.has(demo)) {
      const no = refused.get(demo);
      better.set(demo, betterOutside(demo, no ? copies.filter((copy) => !no.has(pathKey(copy.path))) : copies, paths));
    }
    return better.get(demo);
  }

  const tell = () => listeners.forEach((listener) => listener());

  async function askAbout(demos, opened) {
    demos.forEach((demo) => asking.add(demo));
    const found = await ask(demos.map(projectDemo), opened);
    demos.forEach((demo) => asking.delete(demo));
    if (opened && found) demos.forEach((demo) => answeredOpen.add(demo));
    const said = (demo) => JSON.stringify(betterKnown(demo));
    const changed = demos.filter((demo, i) => {
      if (!opened && answeredOpen.has(demo)) return false;
      const before = said(demo);
      // Not answered: what is known stays, or it is as if there were none until it is opened.
      if (found || !answers.has(demo)) answers.set(demo, found?.[i] ?? []);
      known.better.delete(demo);
      return said(demo) !== before;
    });
    if (changed.length > 0) tell();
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
    // Nobody listens with the new look off.
    if (listeners.size === 0) return;
    const again = getDemos().filter((demo) => !asking.has(demo) && answers.get(demo)?.some((copy) => copy.driveGone));
    [true, false].forEach((opened) => {
      const demos = again.filter((demo) => answeredOpen.has(demo) === opened);
      if (demos.length > 0) askAbout(demos, opened);
    });
  });

  return {
    /** The better copy of `demo` that Studio knows of, or null; asks when it hasn't yet. */
    betterOf(demo) {
      if (!answers.has(demo) && !asking.has(demo)) askSoon(demo);
      return betterKnown(demo);
    },
    /** `demos` are the open ones: asked about again as they are opened, with what the
     *  backend reads only then. */
    opened(demos) {
      if (demos.length === open.length && demos.every((demo, i) => demo === open[i])) return;
      open = [...demos];
      if (open.length > 0) askAbout(open, true);
    },
    /** The copy at `path` turned out no better than `demo`. */
    refuse(demo, path) {
      refused.set(demo, new Set([...(refused.get(demo) ?? []), pathKey(path)]));
      known.better.delete(demo);
    },
    tell,
    /** Calls `listener` when an answer changed, or tell() says so; returns what stops that. */
    onChange(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}
