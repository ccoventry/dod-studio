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
  const at = items.indexOf(document.activeElement);
  // Focus outside the dialog (at -1) is brought back in, to the first control or the last.
  const wrapTo = e.shiftKey && at <= 0 ? items[items.length - 1] : !e.shiftKey && (at === -1 || at === items.length - 1) ? items[0] : null;
  if (!wrapTo) return;
  e.preventDefault?.();
  wrapTo.focus();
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
  dialog.list.children[0]?.focus();

  const answer = new Promise((resolve) => {
    const close = (choice) => {
      window.removeEventListener('keydown', onKey, true);
      dialog.modal.remove();
      before?.focus?.();
      resolve(choice);
    };
    function onKey(e) {
      // Only a confirm box drawn above this one (z-index 1100) takes Esc
      // first: every other dialog is below it, so Esc is for this one.
      if (e.key === 'Escape' && !isThemedConfirmOpen()) {
        e.stopPropagation?.();
        close({ kind: 'cancel' });
      } else if (e.key === 'Tab' && !isThemedConfirmOpen()) {
        trapTab(e, dialog);
      }
    }
    finish = close;
    window.addEventListener('keydown', onKey, true);
    dialog.studio.addEventListener('click', () => close({ kind: 'studio' }));
    dialog.cancel.addEventListener('click', () => close({ kind: 'cancel' }));
  });
  return { answer, add: shown.add, list: shown.list };
}
