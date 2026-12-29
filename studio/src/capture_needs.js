// capture_needs.js
// What a press on Clips still lacks to capture or render: HLAE, or a folder. It is asked
// for as the button is pressed, so someone whose answer in Setup left those steps out is
// held up only once they need them (#1599). Half-Life is left to Setup, whose step has
// more to pick than one path. The fields and folders are Setup's own (setup_wiring.js).

import { button, el } from './shell_nodes.js';
import { RUN } from './clips_page_logic.js';
import { returnDialogFocus, takeDialogFocus } from './dialog_focus.js';
import { isDialogOpenBesides } from './themed_confirm.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { sharedSetup } from './setup_shared.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CAPTURE_NEEDS;

/** Draws the open question again, or null. */
let redraw = null;

const NEEDED = {
  [RUN.CAPTURE]: ['hl', 'hlae', 'captures'],
  [RUN.CAPTURE_AND_RENDER]: ['hl', 'hlae', 'captures', 'renders'],
  [RUN.RENDER]: ['renders'],
};

/** What the dialog lets go on: `{ go, why, onlyCapture }`. `go`: nothing is missing and
 *  `notReady` has no reason; `why` that reason once it is the only thing left;
 *  `onlyCapture`: a capture could start now, only the clip folder is missing. */
export function askState({ mode, missing, notReady }) {
  const onlyRenders = missing.length === 1 && missing[0] === 'renders';
  return {
    go: !missing.length && !notReady,
    why: !missing.length || (onlyRenders && mode === RUN.CAPTURE_AND_RENDER) ? notReady : '',
    onlyCapture: mode === RUN.CAPTURE_AND_RENDER && onlyRenders && !notReady,
  };
}

/** The steps `mode` lacks, in Setup's order. */
export const missingFor = (mode) => sharedSetup()?.missing(NEEDED[mode]) ?? [];

/** What the button's tooltip says it asks for, or ''. */
export function asksFor(mode) {
  const keys = missingFor(mode);
  return keys.length ? S.asksFor(keys) : '';
}

function row(key) {
  const node = el('div', 'page-row');
  node.dataset.need = key;
  const head = el('div', 'page-row-head');
  head.append(el('h3', 'page-row-label', S.ROWS[key].label), el('p', 'page-row-hint', S.ROWS[key].hint));
  const control = el('div', 'page-row-control');
  const value = el('span', 'clips-needs-value');
  value.setAttribute('role', 'status');
  const pick = button('', S.ROWS[key].button, { onClick: () => sharedSetup().fix(key) });
  pick.setAttribute('aria-label', `${S.ROWS[key].button}: ${S.ROWS[key].label}`);
  control.append(value, pick);
  if (key === 'hlae') control.append(button('page-link', STRINGS.SETUP.HLAE_GET, { onClick: () => sharedSetup().openHlaePage() }));
  node.append(head, control);
  const draw = (isMissing) => {
    node.classList.toggle('clips-needs-done', !isMissing);
    const text = sharedSetup().valueOf(key) || STRINGS.SETUP.NOT_SET;
    if (value.textContent !== text) value.textContent = text;
  };
  return { node, pick, draw };
}

/**
 * Starts `run()` once nothing is missing, asking for what is.
 * @param {{ mode: string, label: string, notReady?: () => string, run: () => void,
 *   onlyCapture?: () => void }} asked  `label` names what starts, on its button;
 *   `notReady` says why it still can't, or ''.
 */
export function askForMissing({ mode, label, notReady = () => '', run, onlyCapture }) {
  const keys = missingFor(mode);
  if (!keys.length) {
    run();
    return;
  }
  const setup = sharedSetup();
  logFrontendEvent(S.askedLog(keys));
  if (keys.includes('hl')) {
    setup.useForClips();
    setup.openAt('hl');
    return;
  }
  const modal = el('div', 'modal');
  modal.id = 'clips-needs-modal';
  modal.setAttribute('role', 'dialog');
  modal.setAttribute('aria-modal', 'true');
  modal.setAttribute('aria-labelledby', 'clips-needs-title');
  const title = el('h2', '', mode === RUN.RENDER ? S.TITLE_RENDER : S.TITLE_CAPTURE);
  title.id = 'clips-needs-title';
  const rows = new Map(keys.map((key) => [key, row(key)]));
  const why = el('p', 'clips-needs-why');
  why.setAttribute('role', 'status');
  /** Rendering a clip that is there needs none of a capture's steps, so it leaves what
   *  Studio is used for, and with it what Setup asks for, alone. */
  const goOn = (start) => () => {
    close();
    if (mode !== RUN.RENDER) setup.useForClips();
    start();
  };
  const go = button('primary-btn', label, { onClick: goOn(run) });
  const only = button('', S.ONLY_CAPTURE, { title: S.ONLY_CAPTURE_TITLE, onClick: goOn(onlyCapture) });
  const buttons = el('div', 'clips-needs-buttons');
  buttons.append(button('', S.CANCEL, { onClick: close }), only, go);
  const content = el('div', 'modal-content clips-needs');
  content.append(title, ...[...rows.values()].map(({ node }) => node), why, buttons);
  modal.append(content);

  function draw() {
    const now = missingFor(mode);
    rows.forEach(({ draw: drawRow }, key) => drawRow(now.includes(key)));
    const state = askState({ mode, missing: now, notReady: notReady() });
    go.disabled = !state.go;
    only.hidden = !onlyCapture || !state.onlyCapture;
    if (why.textContent !== state.why) why.textContent = state.why;
  }
  function onKey(e) {
    if (e.key === 'Escape' && !e.repeat && !isDialogOpenBesides(modal)) close();
  }
  function close() {
    redraw = null;
    window.removeEventListener('keydown', onKey, true);
    modal.style.display = 'none';
    returnDialogFocus(modal);
    modal.remove();
  }
  redraw = draw;
  draw();
  document.body.append(modal);
  window.addEventListener('keydown', onKey, true);
  takeDialogFocus(modal, rows.get(keys[0]).pick);
}

/** After Setup or Start Capture Batch changed: the open question says what is left. */
export const refreshMissing = () => redraw?.();
