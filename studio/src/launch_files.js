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
import { createBurst } from './open_burst.js';
import { needsAnalyzerChoice, joinDemoList, resolveAnalyzerChoice, demTargetNames } from './analyzer_demo_choice.js';
import { askAnalyzerDemo } from './analyzer_demo_choice_dialog.js';

const DEM_TARGETS = ['analyzer', 'queue'];
// How long the page waits after the last "files handed over" event before
// taking them: the copies Explorer starts for one selection arrive within a
// few tens of milliseconds of each other.
const QUIET_MS = 300;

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
  setDemTarget = () => {},
  askDemo = askAnalyzerDemo,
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
  // What the burst being told as one has opened so far (open_burst.js).
  const burst = createBurst();
  // The quiet spell being waited out before the next take (drainWhenQuiet).
  let settling = null;
  // The open question of which demo the Analyzer shows, while there is one.
  let picker = null;
  // When the last question was up, and how it was answered: a batch that
  // arrived while it was up but missed its list was already on its way, and
  // is answered with it, not opened over the answer.
  let lastQuestion = { askedAt: Infinity, answeredAt: -Infinity, kind: null };

  const O = STRINGS.OPENED_FILES;

  // A file the window can't take is named in a toast and counted in the
  // log, never left out silently (#2079's review).
  function sayNotOpened(text, projects) {
    toast(text, 'warning', 8000);
    log(O.notOpenedLog(projects));
  }

  /** Adds `demos` to the queue; false when a scan running beside it refused them. */
  async function addToQueue(demos, settingSwitched = false) {
    // A second scan beside a running one is refused, as a drop's is
    // (demo_drop.js): both would write the queue at once.
    if (isScanning()) {
      const names = demos.map(nameOf);
      toast(settingSwitched ? O.studioScanToast(names, demTargetNames()) : STRINGS.DROP.openedWhileScanningToast(names), 'warning', 8000);
      return false;
    }
    showQueue();
    await addDemosToQueue(demos);
    return true;
  }

  // The batch's project: the first of a burst opens, the rest are named.
  async function openProjects({ project, otherProjects }, earlier) {
    if (!project) return;
    if (earlier.project) {
      // The burst's first project is open: a window holds one, so this
      // batch's don't replace it.
      const names = [project, ...otherProjects].map(nameOf);
      sayNotOpened(O.projectsNotOpenedToast(nameOf(earlier.project), names), names.length);
    } else if (await openProject(project)) {
      burst.setProject(project);
      if (otherProjects.length) {
        sayNotOpened(O.projectsNotOpenedToast(nameOf(project), otherProjects.map(nameOf)), otherProjects.length);
      }
    } else {
      // Cancelled at the unsaved-changes prompt, Load Session's dialog was
      // up, or a batch, a scan or a demo's Split or Repair holds the project:
      // none of them opened.
      const names = [project, ...otherProjects].map(nameOf);
      sayNotOpened(O.noProjectOpenedToast(names), names.length);
    }
  }

  // `arrivedAt` is when the event that started this batch came, or null for
  // a batch nobody handed over (Studio's own start-up files, a test).
  async function openBatch(arrivedAt, taken = null) {
    const earlier = burst.begin(arrivedAt, now());
    const files = taken || routeOpenedFiles(await take());
    await openProjects(files, earlier);
    if (files.demos.length === 0) return;
    if (normalizeDemTarget(getDemTarget()) === 'queue') {
      await addToQueue(files.demos);
    } else {
      await openInAnalyzer(files.demos, earlier, arrivedAt);
    }
  }

  // The Analyzer shows one demo, so more than one asks which (#2051). The
  // demo an earlier batch of the same burst showed is in the list too.
  async function openInAnalyzer(demos, earlier, arrivedAt) {
    const { askedAt, answeredAt, kind } = lastQuestion;
    // Late: it came while the question was up, or it is a slow copy of the
    // selection asked about that waited behind the project's own prompt.
    const late = arrivedAt !== null && arrivedAt <= answeredAt && (arrivedAt >= askedAt || earlier.answered);
    if (late && (kind === 'cancel' || kind === 'pick')) {
      const names = demos.map(nameOf);
      toast(kind === 'cancel' ? O.cancelledToast(names) : O.pickedToast(names), 'warning', 8000);
      log(O.analyzerChoiceLog.lateCopy(demos.length, kind));
      return;
    }
    const all = joinDemoList(earlier.demo ? [earlier.demo] : [], demos);
    if (!needsAnalyzerChoice(all, 'analyzer')) {
      showAnalyzerTab();
      await openDemoInAnalyzer(demos[0]);
      burst.setDemo(demos[0]);
      return;
    }
    await actOnChoice(await askWhichDemo(all));
  }

  // Shows the question and waits for its answer (and the list as it ended:
  // demos joined while it was open).
  async function askWhichDemo(all) {
    log(O.analyzerChoiceLog.asked(all.length));
    const askedAt = now();
    picker = askDemo(all);
    const open = picker;
    const choice = await open.answer;
    picker = null;
    // The burst is answered: a later single demo opens without asking again.
    burst.setAnswered();
    const list = open.list();
    const result = resolveAnalyzerChoice(choice, list);
    lastQuestion = { askedAt, answeredAt: now(), kind: choice?.kind };
    return { result, count: list.length };
  }

  async function actOnChoice({ result, count }) {
    if (result.action === 'analyzer') {
      log(O.analyzerChoiceLog.picked(count));
      showAnalyzerTab();
      await openDemoInAnalyzer(result.path);
    } else if (result.action === 'queue') {
      // The click is an explicit choice: the setting switches even when a
      // scan keeps the demos out of the queue this time, so opening them
      // again lands in the queue without a second question.
      setDemTarget(result.setTarget);
      const queued = await addToQueue(result.demos, true);
      log(queued ? O.analyzerChoiceLog.studio(result.demos.length, demTargetNames())
        : O.analyzerChoiceLog.studioNotQueued(result.demos.length, demTargetNames()));
    } else {
      log(O.analyzerChoiceLog.cancelled(count));
    }
  }

  async function joinOpenQuestion(arrivedAt) {
    const open = picker;
    const taken = routeOpenedFiles(await take().catch((err) => {
      console.error('Taking files handed over from Explorer failed:', err);
      log(O.failedLog(err));
      return [];
    }));
    if (taken.demos.length && picker === open) {
      const added = open.add(taken.demos);
      if (added) log(O.analyzerChoiceLog.added(added));
      taken.demos = [];
    }
    if (!taken.project && !taken.demos.length) return;
    return runBatch(arrivedAt, taken);
  }

  function runBatch(arrivedAt, taken = null) {
    chain = chain.then(() => openBatch(arrivedAt, taken))
      .catch((err) => {
        console.error('Opening files from Explorer failed:', err);
        log(O.failedLog(err));
      });
    return chain;
  }

  function drain(arrivedAt = null) {
    // A question about which demo to open is up: demos that arrive now join
    // its list instead of waiting behind it for a second question.
    if (picker) return joinOpenQuestion(arrivedAt);
    return runBatch(arrivedAt);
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
