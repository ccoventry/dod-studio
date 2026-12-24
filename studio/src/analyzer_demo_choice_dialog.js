// analyzer_demo_choice_dialog.js
// The question analyzer_demo_choice.js asks: the selected demos as buttons
// (one opens in the Demo Analyzer), a button to open them all in Studio and
// make that the setting, and Cancel. Demos that arrive while it is open are
// added to its list with `add`.

import { STRINGS } from './strings.js';
import { fileNameOf, folderOf, shortFolder } from './path_display.js';
import { isThemedConfirmOpen } from './themed_confirm.js';
import { demTargetNames } from './analyzer_demo_choice.js';

const S = () => STRINGS.OPENED_FILES.analyzerChoice;

function element(tag, className, text) {
  const el = document.createElement(tag);
  if (className) el.className = className;
  if (text !== undefined) el.textContent = text;
  return el;
}

function demoButton(path) {
  const button = element('button', 'analyzer-choice-demo');
  button.type = 'button';
  button.title = `${S().OPEN_ONE_TITLE}: ${path}`;
  button.append(
    element('span', 'analyzer-choice-name', fileNameOf(path) || path),
    element('span', 'analyzer-choice-folder', shortFolder(folderOf(path))),
  );
  return button;
}

/** The dialog's elements: the modal, the demo list, the message line and the two buttons. */
function buildDialog() {
  const modal = element('div', 'modal');
  modal.id = 'analyzer-choice-modal';
  modal.setAttribute('role', 'dialog');
  modal.setAttribute('aria-modal', 'true');
  modal.setAttribute('aria-labelledby', 'analyzer-choice-title');
  const content = element('div', 'modal-content analyzer-choice-content');
  const heading = element('h2', '', S().TITLE);
  heading.id = 'analyzer-choice-title';
  const message = element('p');
  const list = element('div', 'analyzer-choice-list');
  const studio = element('button', 'primary-btn', S().OPEN_IN_STUDIO);
  studio.id = 'analyzer-choice-studio-btn';
  studio.type = 'button';
  const cancel = element('button', '', S().CANCEL);
  cancel.id = 'analyzer-choice-cancel-btn';
  cancel.type = 'button';
  const buttons = element('div', 'analyzer-choice-buttons');
  buttons.append(studio, cancel);
  const note = element('p', 'analyzer-choice-note', S().openInStudioNote(demTargetNames()));
  content.append(heading, message, list, note, buttons);
  modal.append(content);
  return { modal, message, list, studio, cancel };
}

/** The demos listed so far, and the list's buttons. `add` returns how many were new. */
function createDemoList({ message, list }, onPick) {
  const shown = [];
  const add = (paths) => {
    let added = 0;
    for (const path of paths) {
      if (shown.includes(path)) continue;
      shown.push(path);
      added += 1;
      const button = demoButton(path);
      button.addEventListener('click', () => onPick(path));
      list.append(button);
    }
    message.textContent = S().message(shown.length);
    return added;
  };
  return { add, list: () => [...shown] };
}

/** The focusable controls inside the dialog, in Tab order. */
const focusables = (dialog) => [...dialog.list.children, dialog.studio, dialog.cancel];

/** Tab stays inside the dialog: it wraps from the last control to the first and back. */
function trapTab(e, dialog) {
  const items = focusables(dialog);
  const last = items.length - 1;
  const at = items.indexOf(document.activeElement);
  // Focus outside the dialog (at -1) is brought back in, to the first control or the last.
  const leaving = e.shiftKey ? at <= 0 : at === -1 || at === last;
  if (!leaving) return;
  e.preventDefault?.();
  items[e.shiftKey ? last : 0].focus();
}

/** Whether a dialog drawn above this one is open (styles.css, #analyzer-choice-modal):
 *  a confirm box, or the unsaved-changes prompt of a Studio being closed. */
function isDialogAbove() {
  if (isThemedConfirmOpen()) return true;
  const unsaved = document.querySelector?.('#unsaved-changes-modal');
  return Boolean(unsaved) && unsaved.style.display !== 'none';
}

const isPress = (e) => e.key === 'Enter' || e.key === ' ';

function stopKey(e) {
  e.preventDefault?.();
  e.stopPropagation?.();
}

/** With a dialog above, this one's keys do nothing: Enter and Space pressed
 *  for the one above don't press the button focus was left on here. */
function yieldKey(e, dialog) {
  if (isPress(e) && focusables(dialog).includes(document.activeElement)) stopKey(e);
}

/** Enter or Space with the focus still in the window beneath (a dialog that
 *  was above has closed) presses nothing there: the first demo gets the focus. */
function keepPressInside(e, dialog) {
  const items = focusables(dialog);
  if (items.includes(document.activeElement)) return;
  stopKey(e);
  items[0].focus();
}

/**
 * Shows the question for `demos`. `answer` resolves to a choice
 * ({kind: 'pick', path}, {kind: 'studio'} or {kind: 'cancel'}, Esc included)
 * and the dialog is gone by then; `add(paths)` extends the list while open and
 * `list()` is the list as it stands.
 */
export function askAnalyzerDemo(demos) {
  const dialog = buildDialog();
  const before = document.activeElement;
  let finish = () => {};
  const shown = createDemoList(dialog, (path) => finish({ kind: 'pick', path }));
  shown.add(demos);
  document.body.append(dialog.modal);
  if (!isDialogAbove()) dialog.list.children[0]?.focus();

  const answer = new Promise((resolve) => {
    const close = (choice) => {
      window.removeEventListener('keydown', onKey, true);
      dialog.modal.remove();
      before?.focus?.();
      resolve(choice);
    };
    function onKey(e) {
      // Every dialog but the ones isDialogAbove names is below this one, so
      // Esc and Tab are for this one.
      if (isDialogAbove()) {
        yieldKey(e, dialog);
      } else if (e.key === 'Escape') {
        e.stopPropagation?.();
        close({ kind: 'cancel' });
      } else if (e.key === 'Tab') {
        trapTab(e, dialog);
      } else if (isPress(e)) {
        keepPressInside(e, dialog);
      }
    }
    finish = close;
    window.addEventListener('keydown', onKey, true);
    dialog.studio.addEventListener('click', () => close({ kind: 'studio' }));
    dialog.cancel.addEventListener('click', () => close({ kind: 'cancel' }));
  });
  return { answer, add: shown.add, list: shown.list };
}
