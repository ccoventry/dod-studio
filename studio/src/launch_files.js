// launch_files.js
// Files Windows asks DoD Studio to open (#528): a `.dodstudio` project
// double-clicked in Explorer, or a `.dem` opened with Open With. The backend
// keeps them (open_files.rs) until this asks, once at startup and again each
// time a later double-click hands the running window more.
//
// A project opens through project_session.js's openProject, the same path as
// Load Project (unsaved-changes prompt, missing-demo check, rescan offer).
// A demo goes where Settings says: the Demo Analyzer, or Studio's queue.

import { listen } from '@tauri-apps/api/event';
import { takeOpenFiles, logFrontendEvent } from './ipc_bridge.js';
import { isProjectFile, isDemoFile } from './project_file_type.js';
import { fileNameOf } from './path_display.js';
import { showToast } from './toast.js';
import { switchNavTab, setCaptureDetailSubtab } from './nav.js';
import { STRINGS } from './strings.js';

const DEM_TARGETS = ['analyzer', 'queue'];
// How long the page waits after the last "files handed over" event before
// taking them: the copies Explorer starts for one selection arrive within a
// few tens of milliseconds of each other.
const QUIET_MS = 300;
// A batch that arrives this soon after the last was taken is the rest of the
// same burst (one that a slow copy split anyway), and is told as one with it.
const SAME_BURST_MS = 2000;

/** Studio's Highlights sub-tab, where the Master Demo Queue is: Studio
 *  otherwise reopens on whichever sub-tab was last shown. */
export function showCaptureQueue() {
  switchNavTab('workspace');
  setCaptureDetailSubtab('highlights');
}

function showAnalyzer() {
  switchNavTab('demo-analyzer');
}

/** `paths` sorted into what to do: the project to open (the first one; a
 *  window holds one project), the other projects, which are not opened, and
 *  the demos. Anything else is dropped. */
export function routeOpenedFiles(paths) {
  const list = Array.isArray(paths) ? paths.filter((p) => typeof p === 'string' && p) : [];
  const projects = list.filter(isProjectFile);
  return {
    project: projects[0] || null,
    otherProjects: projects.slice(1),
    demos: list.filter(isDemoFile),
  };
}

const nameOf = (path) => fileNameOf(path) || path;

/** The saved setting made safe: the Demo Analyzer unless it says `queue`. */
export function normalizeDemTarget(raw) {
  return DEM_TARGETS.includes(raw) ? raw : 'analyzer';
}

/**
 * @param {object} app  What this needs from main.js: openProject(path) from
 *   project_session.js, openDemoInAnalyzer(path), addDemosToQueue(paths)
 *   (queue_scan.js's triggerAutoScan), getDemTarget(), the setting, and
 *   isScanning() (queue_scan.js). `take`, `listenFor`, `toast`, `log`, the
 *   tab switches `showQueue` and `showAnalyzerTab`, the quiet spell
 *   `quietMs` and the clock `now` are swappable for tests.
 */
export function createLaunchFiles({
  openProject,
  openDemoInAnalyzer,
  addDemosToQueue,
  getDemTarget,
  isScanning = () => false,
  take = takeOpenFiles,
  listenFor = listen,
  toast = showToast,
  log = logFrontendEvent,
  showQueue = showCaptureQueue,
  showAnalyzerTab = showAnalyzer,
  quietMs = QUIET_MS,
  now = () => Date.now(),
}) {
  // One batch at a time: a second double-click while the unsaved-changes
  // prompt of the first is open waits for it.
  let chain = Promise.resolve();
  // What the last batch taken opened, and when, so a burst that still
  // reaches the page in two batches is told as one (see openBatch).
  let previous = { at: -Infinity, project: null, demo: null };
  // The quiet spell being waited out before the next take (drainWhenQuiet).
  let settling = null;

  // A file the window can't take is named in a toast and counted in the
  // log, never left out silently (#2079's review).
  function sayNotOpened(text, projects, demos) {
    toast(text, 'warning', 8000);
    log(STRINGS.OPENED_FILES.notOpenedLog(projects, demos));
  }

  // `arrivedAt` is when the event that started this batch came, or null for
  // a batch nobody handed over (Studio's own start-up files, a test).
  async function openBatch(arrivedAt) {
    const sameBurst = arrivedAt !== null && arrivedAt - previous.at < SAME_BURST_MS;
    const earlier = sameBurst ? previous : { project: null, demo: null };
    previous = { at: now(), project: earlier.project, demo: earlier.demo };
    const { project, otherProjects, demos } = routeOpenedFiles(await take());
    if (project && earlier.project) {
      // The burst's first project is open: a window holds one, so this
      // batch's don't replace it.
      const names = [project, ...otherProjects].map(nameOf);
      sayNotOpened(STRINGS.OPENED_FILES.projectsNotOpenedToast(nameOf(earlier.project), names), names.length, 0);
      previous.project = earlier.project;
    } else if (project) {
      if (await openProject(project)) {
        previous.project = project;
        if (otherProjects.length) {
          const text = STRINGS.OPENED_FILES.projectsNotOpenedToast(nameOf(project), otherProjects.map(nameOf));
          sayNotOpened(text, otherProjects.length, 0);
        }
      } else {
        // Cancelled at the unsaved-changes prompt, or Load Session's dialog
        // was up: none of them opened.
        const names = [project, ...otherProjects].map(nameOf);
        sayNotOpened(STRINGS.OPENED_FILES.noProjectOpenedToast(names), names.length, 0);
      }
    }
    if (demos.length === 0) return;
    if (normalizeDemTarget(getDemTarget()) === 'queue') {
      // A second scan beside a running one is refused, as a drop's is
      // (demo_drop.js): both would write the queue at once.
      if (isScanning()) {
        toast(STRINGS.DROP.openedWhileScanningToast(demos.map((p) => fileNameOf(p) || p)), 'warning', 8000);
        return;
      }
      showQueue();
      await addDemosToQueue(demos);
    } else {
      // The Analyzer shows one demo: the last one opened. The one an
      // earlier batch of the same burst showed is replaced, so it is named
      // with the rest.
      const opened = demos[demos.length - 1];
      const otherDemos = [...(earlier.demo ? [earlier.demo] : []), ...demos.slice(0, -1)];
      showAnalyzerTab();
      await openDemoInAnalyzer(opened);
      previous.demo = opened;
      // Said once the demo is open, not before (#2079's review).
      if (otherDemos.length) {
        const text = STRINGS.OPENED_FILES.demosNotOpenedToast(nameOf(opened), otherDemos.map(nameOf));
        sayNotOpened(text, 0, otherDemos.length);
      }
    }
  }

  function drain(arrivedAt = null) {
    chain = chain.then(() => openBatch(arrivedAt))
      .catch((err) => console.error('Opening files from Explorer failed:', err));
    return chain;
  }

  // The backend tells the page once per copy that handed files over, so ten
  // demos opened together come as ten events: the take waits for a quiet
  // spell after the last, so the burst is one batch, not "1, then 9"
  // (#2079's review). Every event of the spell resolves with that batch.
  function drainWhenQuiet() {
    if (!settling) {
      let resolve;
      const done = new Promise((r) => { resolve = r; });
      settling = { timer: null, done, resolve, arrivedAt: now() };
    }
    const spell = settling;
    clearTimeout(spell.timer);
    spell.timer = setTimeout(() => {
      settling = null;
      spell.resolve(drain(spell.arrivedAt));
    }, quietMs);
    return spell.done;
  }

  /** Listens for files handed over later, then opens the ones Studio was
   *  started with. Call once the window is ready. */
  async function start() {
    try {
      await listenFor('open_files_pending', () => drainWhenQuiet());
    } catch (err) {
      console.error('Could not listen for files opened from Explorer:', err);
    }
    return drain();
  }

  return { start, drain };
}
