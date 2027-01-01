// moved_demos_dialog.js
// The list of missing demos that were found somewhere else, a tick on each
// (#1964): use them all, some of them, or none. A dialog of its own rather
// than themed_confirm.js's, whose lists have no ticks. Find Moved Videos
// lists the videos it still didn't find in it too, to forget the ticked ones
// (#1866).
//
// It is about rows of the open project, so project_session.js closes it
// when another project takes its place: the next project's own questions
// must not open on top of it. It stays under every other dialog (styles.css),
// so one that opens by itself meanwhile is answered first.

import { returnDialogFocus, takeDialogFocus } from './dialog_focus.js';
import { STRINGS } from './strings.js';
import { fileNameOf, folderOf, shortFolder } from './path_display.js';
import { isDialogOpenBesides } from './themed_confirm.js';

let closeOpen = null;

/** Closes the list, if it is open, as its cancel button does. */
export function closeMovedDemosDialog() {
  closeOpen?.([]);
}

/** One demo's lines in a list of moved demos: its name (old → new when it
 *  was renamed), the folder it's in now, shortened to the drive and the last
 *  folders, and the full path for the hover text. */
export function movedDemoEntry(path, foundAt) {
  const oldName = fileNameOf(path);
  const newName = fileNameOf(foundAt);
  return {
    primary: oldName === newName ? oldName : STRINGS.MAIN.relocateRenamed(oldName, newName),
    secondary: STRINGS.MAIN.relocateFolder(shortFolder(folderOf(foundAt))),
    title: foundAt,
  };
}

function element(tag, className, text) {
  const el = document.createElement(tag);
  if (className) el.className = className;
  if (text !== undefined) el.textContent = text;
  return el;
}

function tickRow(entry, ticked) {
  const label = element('label', 'moved-demos-row');
  if (entry.title) label.title = entry.title;
  const box = element('input');
  box.type = 'checkbox';
  box.checked = ticked;
  const lines = element('span', 'moved-demos-lines');
  lines.append(element('span', 'moved-demos-name', entry.primary));
  if (entry.secondary) lines.append(element('span', 'moved-demos-folder', entry.secondary));
  label.append(box, lines);
  return { label, box };
}

/**
 * Shows `entries` (`{ primary, secondary?, title? }`, movedDemoEntry's), all
 * ticked unless `tickedAtStart` is false. `useLabel(ticked, total)` names the
 * button that uses the ticked ones. Resolves to the indexes of the ones to
 * use: none when it was cancelled, closed with Esc, or closed by
 * closeMovedDemosDialog. `returnTo()` is where the focus goes back to when
 * what opened the list is gone or disabled (dialog_focus.js's takeDialogFocus).
 */
export function askMovedDemos(entries, {
  title, message, cancelLabel, useLabel = STRINGS.MISSING_DEMOS.useLabel, tickedAtStart = true, returnTo = null,
}) {
  closeMovedDemosDialog();
  const S = STRINGS.MISSING_DEMOS;
  const modal = element('div', 'modal');
  modal.id = 'moved-demos-modal';
  modal.setAttribute('role', 'dialog');
  modal.setAttribute('aria-modal', 'true');
  modal.setAttribute('aria-labelledby', 'moved-demos-title');
  modal.setAttribute('aria-describedby', 'moved-demos-message');
  const content = element('div', 'modal-content moved-demos-content');
  const heading = element('h2', '', title);
  heading.id = 'moved-demos-title';
  const explanation = element('p', '', message);
  explanation.id = 'moved-demos-message';
  const list = element('div', 'moved-demos-list');
  const rows = entries.map((entry) => tickRow(entry, tickedAtStart));
  list.append(...rows.map((r) => r.label));
  const all = tickRow({ primary: S.ALL }, tickedAtStart);
  all.label.classList.add('moved-demos-all');
  all.label.hidden = entries.length < 2;
  const use = element('button', 'primary-btn');
  use.id = 'moved-demos-use-btn';
  use.type = 'button';
  const cancel = element('button', '', cancelLabel);
  cancel.id = 'moved-demos-cancel-btn';
  cancel.type = 'button';
  const buttons = element('div', 'moved-demos-buttons');
  buttons.append(use, cancel);
  content.append(heading, explanation, all.label, list, buttons);
  modal.append(content);

  const ticked = () => rows.flatMap((r, i) => (r.box.checked ? [i] : []));
  const sync = () => {
    const n = ticked().length;
    use.textContent = useLabel(n, rows.length);
    use.disabled = n === 0;
    all.box.checked = n === rows.length;
    all.box.indeterminate = n > 0 && n < rows.length;
  };
  list.addEventListener('change', sync);
  all.box.addEventListener('change', () => {
    rows.forEach((r) => { r.box.checked = all.box.checked; });
    sync();
  });
  sync();
  document.body.append(modal);
  // Tab stays inside until it closes (dialog_focus.js), which also leaves the
  // focus with a dialog drawn over this one. Nothing ticked yet: the use
  // button is greyed out and can't take focus.
  takeDialogFocus(modal, use.disabled ? cancel : use, { returnTo });

  return new Promise((resolve) => {
    const close = (answer) => {
      closeOpen = null;
      window.removeEventListener('keydown', onKey, true);
      modal.style.display = 'none';
      returnDialogFocus(modal);
      modal.remove();
      resolve(answer);
    };
    function onKey(e) {
      // Esc is for the dialog on top. A held Esc's repeats are not: the first
      // press closed a box above this one.
      if (e.key === 'Escape' && !e.repeat && !isDialogOpenBesides(modal)) close([]);
    }
    closeOpen = close;
    // Capturing, so it runs before a dialog above closes itself on this key.
    window.addEventListener('keydown', onKey, true);
    use.addEventListener('click', () => close(ticked()));
    cancel.addEventListener('click', () => close([]));
  });
}
