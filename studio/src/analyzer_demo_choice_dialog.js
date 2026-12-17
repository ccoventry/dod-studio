// analyzer_demo_choice_dialog.js
// The question analyzer_demo_choice.js asks: the selected demos as buttons
// (one opens in the Demo Analyzer), a button to open them all in Studio and
// make that the setting, and Cancel. Demos that arrive while it is open are
// added to its list with `add`.

import { STRINGS } from './strings.js';
import { fileNameOf, folderOf, shortFolder } from './path_display.js';
import { isDialogOpenBesides } from './themed_confirm.js';

function element(tag, className, text) {
  const el = document.createElement(tag);
  if (className) el.className = className;
  if (text !== undefined) el.textContent = text;
  return el;
}

function demoButton(path, S) {
  const button = element('button', 'analyzer-choice-demo');
  button.type = 'button';
  button.title = `${S.OPEN_ONE_TITLE}: ${path}`;
  button.append(
    element('span', 'analyzer-choice-name', fileNameOf(path) || path),
    element('span', 'analyzer-choice-folder', shortFolder(folderOf(path))),
  );
  return button;
}

/**
 * Shows the question for `demos`. `answer` resolves to a choice
 * ({kind: 'pick', path}, {kind: 'studio'} or {kind: 'cancel'}, Esc included)
 * and the dialog is gone by then; `add(paths)` extends the list while open.
 */
export function askAnalyzerDemo(demos) {
  const S = STRINGS.OPENED_FILES.analyzerChoice;
  const modal = element('div', 'modal');
  modal.id = 'analyzer-choice-modal';
  modal.setAttribute('role', 'dialog');
  modal.setAttribute('aria-modal', 'true');
  modal.setAttribute('aria-labelledby', 'analyzer-choice-title');
  const content = element('div', 'modal-content analyzer-choice-content');
  const heading = element('h2', '', S.TITLE);
  heading.id = 'analyzer-choice-title';
  const message = element('p');
  const list = element('div', 'analyzer-choice-list');
  const studio = element('button', 'primary-btn', S.OPEN_IN_STUDIO);
  studio.id = 'analyzer-choice-studio-btn';
  studio.type = 'button';
  const cancel = element('button', '', S.CANCEL);
  cancel.id = 'analyzer-choice-cancel-btn';
  cancel.type = 'button';
  const buttons = element('div', 'analyzer-choice-buttons');
  buttons.append(studio, cancel);
  content.append(heading, message, list, element('p', 'analyzer-choice-note', S.OPEN_IN_STUDIO_NOTE), buttons);
  modal.append(content);

  let onChoose = () => {};
  const shown = [];
  const add = (paths) => {
    for (const path of paths) {
      if (shown.includes(path)) continue;
      shown.push(path);
      const button = demoButton(path, S);
      button.addEventListener('click', () => onChoose({ kind: 'pick', path }));
      list.append(button);
    }
    message.textContent = S.message(shown.length);
  };
  add(demos);
  document.body.append(modal);
  list.querySelector('button')?.focus();

  const answer = new Promise((resolve) => {
    const close = (choice) => {
      window.removeEventListener('keydown', onKey, true);
      modal.remove();
      resolve(choice);
    };
    function onKey(e) {
      // Esc is for the dialog on top.
      if (e.key === 'Escape' && !isDialogOpenBesides(modal)) close({ kind: 'cancel' });
    }
    onChoose = close;
    window.addEventListener('keydown', onKey, true);
    studio.addEventListener('click', () => close({ kind: 'studio' }));
    cancel.addEventListener('click', () => close({ kind: 'cancel' }));
  });
  return { answer, add, list: () => [...shown] };
}
