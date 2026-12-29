// setup_use.js
// What this person uses Studio for, the answer to Setup's first question in the new
// look (setup_question.js). It decides which steps Setup asks for (setup_checklist.js)
// and hides or switches off nothing. Settings, under App, shows it too.
//
// - '': a fresh install that hasn't answered yet
// - 'capture': someone who was never asked, and isn't: every step. Every install from
//   before the question reads as this (settings_manager.rs)
// - 'editing', 'sharing': capture and render, by what the finished clips are for
// - 'commands': only Studio's in-game commands
// - 'demos': watching and looking through demos

import { logFrontendEvent } from './ipc_bridge.js';
import { editFormOnly, effectiveSetting, openProjectNumber, setOpenProjectSetting } from './project_settings.js';
import { STRINGS } from './strings.js';

const S = STRINGS.SETUP_PAGE;
const SELECT = '#config-setup-use';
const NOT_ASKED = 'capture';
const ANSWERS = ['', NOT_ASKED, 'editing', 'sharing', 'commands', 'demos'];

/** What the answer to "The finished clips are for" sets. */
const CLIP_SETTINGS = {
  editing: { codec: 'prores_422', fps: '120' },
  sharing: { codec: 'h264', fps: '60' },
};

const codecSelect = () => document.querySelector('#render-codec-select');
const fpsInput = () => document.querySelector('#config-capture-fps');

/** As saved: one a newer Studio wrote is kept until another is picked. */
let saved = NOT_ASKED;

/** Whether Setup was finished, skipped or left in the new look, which then never opens
 *  it by itself again. Today's look has a flag of its own (setup_wiring.js). */
let closed = false;

/** The codec and frame rate "Watching and sharing" took the place of, in this run, with
 *  the open project's own rate as `projectFps` and which project that was as `project`. */
let replaced = null;

/** The answer as one of Setup's own three: 'capture', 'commands' or 'demos'. */
export const kindOfUse = (use) => (use === 'commands' || use === 'demos' ? use : 'capture');

/** What settings_sync.js saves. */
export const setupUseSettings = () => ({ setup_use: saved, setup_closed: closed });

/** The answer Studio goes by. */
export const readSetupUse = () => (ANSWERS.includes(saved) ? saved : NOT_ASKED);

/** What settings_sync.js loads. */
export function applySetupUseSettings(settings) {
  showUse(typeof settings.setup_use === 'string' ? settings.setup_use : NOT_ASKED);
  closed = settings.setup_closed === true;
  replaced = null;
}

export const isSetupClosed = () => closed;

/** Setup opens by itself no more in the new look; the caller saves. */
export function closeSetup() {
  closed = true;
}

/** Someone who set Studio up without the question is never asked it; the caller saves. */
export const neverAskSetupUse = () => showUse(NOT_ASKED);

function showUse(use) {
  saved = use;
  const select = document.querySelector(SELECT);
  if (select) select.value = kindOfUse(readSetupUse());
}

/** Takes a new answer; the caller saves. */
export function setSetupUse(use) {
  showUse(use);
  logFrontendEvent(S.usedForLog(S.ANSWERS[use]));
}

const clipSettings = () => ({ codec: codecSelect().value, fps: fpsInput().value });

/** The capture frame rate in effect: the open project's own (#1085), else the field's. */
const fpsInEffect = () => effectiveSetting('capture_fps', Number(fpsInput().value));

const areSharing = ({ codec, fps }) => codec === CLIP_SETTINGS.sharing.codec && fps === CLIP_SETTINGS.sharing.fps;

/** The answer of someone who captures, by what their clips are set up for. */
export const clipsUse = () => (areSharing(clipSettings()) ? 'sharing' : 'editing');

/** `run(answer)` on a pick in Settings, which leaves the clips' settings alone and goes
 *  by them for what the clips are for. */
export function onSetupUsePicked(run) {
  const select = document.querySelector(SELECT);
  select?.addEventListener('change', () => {
    replaced = null;
    run(select.value === 'capture' ? clipsUse() : select.value);
  });
}

/** Fills Configuration's own fields, as typing there does, so what listens hears it. */
function fillClipFields({ codec, fps }) {
  for (const [field, value] of [[codecSelect(), codec], [fpsInput(), fps]]) {
    if (field.value === value) continue;
    field.value = value;
    for (const type of ['input', 'change']) field.dispatchEvent(new Event(type, { bubbles: true }));
  }
  logFrontendEvent(S.clipSettingsLog(codec, fps));
}

/** Puts back what "Watching and sharing" replaced, where it still shows: Configuration's
 *  codec and rate, and apart from them the rate of the project that was open, as another
 *  one opened since has a rate of its own (#1085). */
function putBackReplaced() {
  const isSameProject = openProjectNumber() === replaced.project;
  const isProjectSharing = String(fpsInEffect()) === CLIP_SETTINGS.sharing.fps;
  if (areSharing(clipSettings())) editFormOnly(() => fillClipFields(replaced));
  if (isSameProject && isProjectSharing) setOpenProjectSetting('capture_fps', replaced.projectFps);
}

/**
 * The render codec and capture frame rate that go with an answer to the question.
 * @param {string} answer
 * @param {{ before: string, forClips: boolean }} pick  the answer it replaces, and
 *   whether it was given to "The finished clips are for", which names what it sets.
 *   Any other answer sets nothing, but puts back what "Watching and sharing" replaced
 *   in this run, unless it was changed since, here or in the open project.
 */
export function applyClipSettings(answer, { before, forClips }) {
  if (forClips) {
    if (answer === 'sharing') replaced = { ...clipSettings(), projectFps: fpsInEffect(), project: openProjectNumber() };
    fillClipFields(CLIP_SETTINGS[answer]);
    // The project may lack the rate though the field shows it (#1085).
    setOpenProjectSetting('capture_fps', Number(CLIP_SETTINGS[answer].fps));
  } else if (before === 'sharing' && replaced) {
    putBackReplaced();
  }
  if (answer !== 'sharing') replaced = null;
}
