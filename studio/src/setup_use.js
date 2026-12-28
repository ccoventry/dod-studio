// setup_use.js
// What this person uses Studio for, the answer to Setup's first question in the new
// look (setup_question.js). It decides which steps Setup asks for (setup_checklist.js)
// and hides or switches off nothing. Settings, under App, shows it too.
//
// - '': a fresh install that hasn't answered yet
// - 'capture': capture and render, by someone who was never asked. Every install from
//   before the question reads as this (settings_manager.rs), and gets no question
// - 'editing', 'sharing': capture and render, by what the finished clips are for
// - 'commands': only Studio's in-game commands
// - 'demos': watching and looking through demos

import { logFrontendEvent } from './ipc_bridge.js';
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

/** The answer as one of Setup's own three: 'capture', 'commands' or 'demos'. */
export const kindOfUse = (use) => (use === 'commands' || use === 'demos' ? use : 'capture');

/** What settings_sync.js saves as `setup_use`. */
export const savedSetupUse = () => saved;

/** The answer Studio goes by. */
export const readSetupUse = () => (ANSWERS.includes(saved) ? saved : NOT_ASKED);

/** What settings_sync.js loads. */
export function applySetupUse(value) {
  saved = typeof value === 'string' ? value : NOT_ASKED;
  const select = document.querySelector(SELECT);
  if (select) select.value = kindOfUse(readSetupUse());
}

/** Takes a new answer; the caller saves. */
export function setSetupUse(use) {
  applySetupUse(use);
  logFrontendEvent(S.usedForLog(S.ANSWERS[use] ?? S.USES[use].label));
}

/** `run(answer)` on a pick in Settings, which leaves the clips' settings alone. */
export function onSetupUsePicked(run) {
  const select = document.querySelector(SELECT);
  select?.addEventListener('change', () => run(select.value));
}

/** Puts one of CLIP_SETTINGS in Configuration's own fields, so what listens there hears it. */
function useClipSettings({ codec, fps }) {
  for (const [field, value] of [[codecSelect(), codec], [fpsInput(), fps]]) {
    if (field.value === value) continue;
    field.value = value;
    field.dispatchEvent(new Event('change', { bubbles: true }));
  }
  logFrontendEvent(S.clipSettingsLog(codec, fps));
}

/**
 * The render codec and capture frame rate that go with an answer to the question.
 * @param {string} answer
 * @param {{ before: string, forClips: boolean }} pick  the answer it replaces, and
 *   whether it was given to "The finished clips are for", which names what it sets.
 *   Any other answer sets nothing, but takes back what "Watching and sharing" set.
 */
export function applyClipSettings(answer, { before, forClips }) {
  const { editing, sharing } = CLIP_SETTINGS;
  if (forClips) useClipSettings(CLIP_SETTINGS[answer]);
  else if (before === 'sharing' && codecSelect().value === sharing.codec && fpsInput().value === sharing.fps) useClipSettings(editing);
}
