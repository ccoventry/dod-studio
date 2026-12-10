// missing_demos.js
// Missing demos in the Master Demo Queue, put together (#1964): the look the
// window's focus starts (demo_file_recheck.js), the one the user asks for
// (missing_demos_look.js), the line above the table ("41 demos are missing",
// Look again) and each missing row's own Look again. Finding and moving the
// rows is project_demos.js's.

import { createDemoFileRecheck } from './demo_file_recheck.js';
import { createMissingDemosLook } from './missing_demos_look.js';
import { setMissingDemosView } from './master_pane.js';
import { STRINGS } from './strings.js';

const LINE = '#missing-demos-line';

/**
 * The line above the queue's table. Built once and then only changed: the
 * focus look redraws the queue between a click's press and release, and a
 * button replaced in between never gets the click.
 */
function createLine(look) {
  const S = STRINGS.MISSING_DEMOS;
  let parts = null;

  function build(line) {
    const spinner = document.createElement('span');
    spinner.className = 'spinner';
    const text = document.createElement('span');
    text.className = 'missing-demos-text';
    text.setAttribute('role', 'status');
    const button = document.createElement('button');
    button.type = 'button';
    button.id = 'look-again-btn';
    button.title = S.LOOK_ALL_TITLE;
    button.addEventListener('click', () => look.lookAgain());
    line.replaceChildren(spinner, text, button);
    return { line, spinner, text, button };
  }

  return function draw(demos) {
    const line = document.querySelector(LINE);
    if (!line) return;
    if (parts?.line !== line) parts = build(line);
    look.dropLookOfGoneRows();
    const missing = demos.filter((d) => d.missing).length;
    const step = look.stepText();
    line.hidden = missing === 0 && step === null;
    parts.spinner.hidden = step === null;
    parts.text.textContent = step ?? S.line(missing);
    parts.button.textContent = look.isLooking() ? S.LOOKING : S.LOOK_AGAIN;
    parts.button.disabled = look.isLooking();
  };
}

/** A missing row's own Look again. */
function lookAgainButton(look, demo) {
  const S = STRINGS.MISSING_DEMOS;
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'look-again-row-btn';
  button.textContent = look.isLookingFor(demo) ? S.LOOKING : S.LOOK_AGAIN;
  button.title = S.LOOK_ONE_TITLE;
  button.disabled = look.isLooking();
  button.addEventListener('click', (e) => {
    e.stopPropagation(); // do not select the row
    look.lookAgain(demo);
  });
  return button;
}

/**
 * @param {object} app  getDemos() the queue, projectDemos project_demos.js's
 *   functions, refreshQueue(changed) queue_state.js's refreshAfterRelocation,
 *   regroup() groups the queue by match again from the analyzer cache, and
 *   missing_demos_look.js's getProjectPath, isHeld and isOpening. `recheck`
 *   holds demo_file_recheck.js's test stand-ins.
 * @returns ensurePresent and lookMissing (demo_file_recheck.js), and
 *   offerOthers (missing_demos_look.js).
 */
export function createMissingDemos({
  getDemos, projectDemos, refreshQueue, regroup = () => {}, getProjectPath, isHeld, isOpening, recheck = {},
}) {
  // A demo that was missing when its project opened has no match or half yet.
  // Only then: the cache is kept by path, so grouping again would take them
  // from a demo that was located since.
  const onReturned = (back) => {
    if (back.some((d) => !d.match_info)) regroup();
  };
  const { ensurePresent, lookMissing, focusLookDone } = createDemoFileRecheck({
    getDemos,
    markDemosGone: projectDemos.markDemosGone,
    markDemosBack: projectDemos.markDemosBack,
    useFoundCopies: projectDemos.useFoundCopies,
    refreshQueue,
    onReturned,
    isLookRunning: () => look.isLooking(),
    isLookingFor: (demo) => look.isLookingFor(demo),
    ...recheck,
  });
  const look = createMissingDemosLook({
    getDemos, projectDemos, focusLookDone, getProjectPath, refreshQueue, isHeld, isOpening, onReturned,
    redrawLine: () => draw(getDemos()),
  });
  const draw = createLine(look);
  setMissingDemosView({ draw, lookAgainButton: (demo) => lookAgainButton(look, demo) });
  return { ensurePresent, lookMissing, offerOthers: look.offerOthers };
}
