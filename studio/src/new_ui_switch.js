// new_ui_switch.js
// The unfinished new look's switch, Configuration > Paths > New look. It is shown,
// and does anything, only in a debug build or one made on this PC: the builds the
// row above it (hook_dll_row.js) is for. An installed release draws today's look
// whatever is saved. Off by default.

import { hookDllOverrideAllowed, logFrontendEvent } from './ipc_bridge.js';
import { hasDemoAuditor } from './auditor_in_build.js';
import { createClipsPage } from './clips_page.js';
import { countPageClips } from './clips_page_logic.js';
import { createDemosPage } from './demos_page.js';
import { createHelpPage } from './help_page.js';
import { createHighlightsSide } from './highlights_side.js';
import { createPageShell } from './page_shell.js';
import { renamePlaces } from './place_names.js';
import { createSettingsPage } from './settings_page.js';
import { createSetupPage } from './setup_page.js';
import { createPopUps } from './pop_ups.js';
import { STRINGS } from './strings.js';

const BOX = '#config-new-ui';

/** The last value loaded or saved, for when the box isn't on the page. */
let saved = false;

/** What settings_sync.js saves as `new_ui`. */
export function readNewUi() {
  return document.querySelector(BOX)?.checked ?? saved;
}

/** What settings_sync.js loads into the box. */
export function applyNewUi(value) {
  saved = value === true;
  const box = document.querySelector(BOX);
  if (box) box.checked = saved;
}

/** Settles once start-up has shown the new look, or left it off. */
let started = Promise.resolve();
export const newUiStarted = () => started;

/** Whether the new look shows now, whatever is saved. */
export const isNewUiShown = () => document.documentElement.classList.contains('new-ui');

/** What the sidebar shows of the project: `{ path, unsaved, newer, clips, demos }`,
 *  `newer` being what to know when a newer build saved it. */
export function projectSummary({ session, demos, takeIndex }) {
  return {
    path: session.currentPath(),
    // A project with nothing in it has nothing to save, whatever was changed.
    unsaved: session.needsSavePrompt(),
    newer: session.newerProjectNote(),
    demos: demos.length,
    clips: countPageClips(demos, takeIndex),
  };
}

/**
 * Shows the switch where it applies and the new look while it is on.
 * @param {object} app  session from project_session.js, getDemos(),
 *   getTakeIndex(), reviewMode (review_mode.js's),
 *   `copies` (queue_covered_demos.js), for a demo with a better copy,
 *   addDemos(paths), which scans demos into the project,
 *   ensureDemoFiles (demo_file_recheck.js's ensurePresent),
 *   `clips` with what else clips_page.js needs of the project, and persist() to
 *   save the settings file.
 */
export function startNewUi(app) {
  started = start(app);
  return started;
}

async function start({ session, getDemos, getTakeIndex, reviewMode, copies, addDemos, ensureDemoFiles, clips, persist }) {
  if (!await hookDllOverrideAllowed()) return;
  await hasDemoAuditor(); // auditor_page.js has opened its tab or greyed it by now, for the sidebar to read
  const box = document.querySelector(BOX);
  document.querySelector('#new-ui-row').style.display = '';
  const shell = createPageShell({ getProject: () => projectSummary({ session, demos: getDemos(), takeIndex: getTakeIndex() }) });
  const demosPage = createDemosPage({ getDemos, reviewMode, copies, persist });
  const clipsPage = createClipsPage({ getDemos, getTakeIndex, ...clips });
  const highlightsSide = createHighlightsSide({ getDemos, reviewMode, getTakeIndex, copies, addDemos, ensureDemoFiles, batch: clipsPage.batch, openClips: clipsPage.openOn });
  const pages = [shell, demosPage, highlightsSide, clipsPage, createSettingsPage(), createHelpPage(), createSetupPage(shell), createPopUps()];
  const show = () => {
    pages.forEach((page) => page.show());
    renamePlaces();
  };
  // The frame last: the pages stand in it.
  const hide = () => {
    pages.toReversed().forEach((page) => page.hide());
    renamePlaces();
  };
  if (box.checked) show();
  box.addEventListener('change', () => {
    saved = box.checked;
    // The switch itself moves, and takes the keyboard along.
    const focused = document.activeElement === box;
    if (saved) show();
    else hide();
    if (focused) box.focus();
    logFrontendEvent(saved ? STRINGS.NEW_UI.onLog : STRINGS.NEW_UI.offLog);
    persist();
  });
}
