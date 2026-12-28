// local_copies_dialog.js
// The window about demos on Google Drive (#1993): the question, with the
// folder the copies go to, and then the copy's progress. local_copies.js
// decides when to show it and does what it answers.

import { STRINGS } from './strings.js';
import { fileNameOf, folderOf, shortFolder } from './path_display.js';
import { gbOrMbText } from './byte_size.js';
import { returnDialogFocus, takeDialogFocus } from './dialog_focus.js';
import { isDialogOpenBesides } from './themed_confirm.js';

/** What the question can be answered with. */
export const ANSWER = Object.freeze({ COPY: 'copy', PLAY: 'play', CANCEL: 'cancel' });

/**
 * What the line under the folder says, and whether the copies can go there.
 * Pure. `room` is the backend's answer (local_copy_room), null while it is
 * asked for or when it couldn't be told: an unknown never blocks the copy,
 * which checks the space itself.
 */
export function roomLine({ folder, room, checking = false }) {
  const S = STRINGS.LOCAL_COPIES;
  const no = (text) => ({ text, canCopy: false, warn: true });
  if (!folder) return no(S.PICK_A_FOLDER);
  if (checking) return { text: S.CHECKING_ROOM, canCopy: false, warn: false };
  const yes = (text) => ({ text, canCopy: true, warn: false });
  if (!room) return yes('');
  if (!room.exists) return no(S.FOLDER_GONE);
  if (room.on_google_drive) return no(S.FOLDER_ON_DRIVE);
  if (room.needed_bytes === 0) return yes(S.NOTHING_TO_COPY);
  const needed = gbOrMbText(room.needed_bytes);
  if (room.free_bytes == null) return yes(S.roomUnknown(needed));
  const free = gbOrMbText(room.free_bytes);
  return room.needed_bytes + room.headroom_bytes > room.free_bytes ? no(S.noRoom(needed, free, gbOrMbText(room.headroom_bytes))) : yes(S.room(needed, free));
}

/** What the progress line says for a `local_copy_progress` event. Pure. */
export function progressText(p) {
  const S = STRINGS.LOCAL_COPIES;
  const [done, total] = [gbOrMbText(p.done_bytes), gbOrMbText(p.total_bytes)];
  if (p.step === 'comparing') return S.comparing(p.file, done, total);
  return p.demos > 1 ? S.copyingOneOf(p.file, p.demo, p.demos, done, total) : S.copying(p.file, done, total);
}

function element(tag, className = '', text = '') {
  const el = document.createElement(tag);
  if (className) el.className = className;
  if (text) el.textContent = text;
  return el;
}

function button(id, text, className = '') {
  const el = element('button', className, text);
  el.id = id;
  el.type = 'button';
  return el;
}

/** The window with its heading, on screen; `close()` takes it off again. */
function openWindow(title, parts) {
  const modal = element('div', 'modal');
  modal.id = 'local-copies-modal';
  modal.setAttribute('role', 'dialog');
  modal.setAttribute('aria-modal', 'true');
  modal.setAttribute('aria-labelledby', 'local-copies-title');
  const content = element('div', 'modal-content local-copies-content');
  const heading = element('h2', '', title);
  heading.id = 'local-copies-title';
  content.append(heading, ...parts);
  modal.append(content);
  document.body.append(modal);
  takeDialogFocus(modal);
  return {
    modal,
    close() {
      modal.style.display = 'none';
      returnDialogFocus(modal);
      modal.remove();
    },
  };
}

function demoRow({ path, bytes }) {
  const row = element('div', 'local-copies-demo');
  row.title = path;
  row.append(
    element('span', 'moved-demos-name', fileNameOf(path)),
    element('span', 'local-copies-size', gbOrMbText(bytes)),
    element('span', 'moved-demos-folder', shortFolder(folderOf(path))),
  );
  return row;
}

/**
 * Asks about `demos` (`[{ path, bytes }]`). `folder` is where the copies go
 * unless the user picks another with Change… (`pickFolder(current)`, resolving
 * to a folder or null); `roomOf(folder)` is the backend's answer about one.
 * Resolves `{ answer, folder }`, `answer` one of ANSWER's.
 */
export function askLocalCopies({ demos, folder, roomOf, pickFolder }) {
  const S = STRINGS.LOCAL_COPIES;
  const list = element('div', 'moved-demos-list local-copies-list');
  list.append(...demos.map(demoRow));
  const folderText = element('span', 'local-copies-folder');
  folderText.id = 'local-copies-folder';
  const change = button('local-copies-change-btn', S.CHANGE);
  change.title = S.CHANGE_TITLE;
  const folderRow = element('div', 'local-copies-folder-row');
  folderRow.append(element('span', 'local-copies-label', S.FOLDER_LABEL), folderText, change);
  const roomEl = element('div', 'setup-muted');
  roomEl.id = 'local-copies-room';
  const copy = button('local-copies-copy-btn', S.COPY, 'primary-btn');
  const play = button('local-copies-play-btn', S.PLAY_ANYWAY);
  play.title = S.PLAY_ANYWAY_TITLE;
  const cancel = button('local-copies-cancel-btn', S.CANCEL);
  const buttons = element('div', 'moved-demos-buttons');
  buttons.append(copy, play, cancel);
  const view = openWindow(S.title(demos.length), [element('p', '', S.message(demos.length)), list, folderRow, roomEl, buttons]);

  let current = folder || '';
  // The newest look at a folder wins over a slower, older one.
  let look = 0;
  // The folder window is open, or opening, which can take seconds: an answer
  // given meanwhile would go with the old folder.
  let picking = false;
  let canCopy = false;
  const drawButtons = () => {
    copy.disabled = picking || !canCopy;
    [play, cancel, change].forEach((b) => { b.disabled = picking; });
  };
  const draw = (state) => {
    const line = roomLine({ folder: current, ...state });
    folderText.textContent = current ? shortFolder(current) : S.NO_FOLDER;
    folderText.title = current;
    roomEl.textContent = line.text;
    roomEl.className = line.warn ? 'setup-note warn' : 'setup-muted';
    canCopy = line.canCopy;
    drawButtons();
    copy.title = line.warn ? line.text : '';
  };
  const checkRoom = async () => {
    look += 1;
    const mine = look;
    if (!current) {
      draw({ room: null });
      return;
    }
    draw({ room: null, checking: true });
    const room = await roomOf(current);
    if (mine === look) draw({ room });
  };
  checkRoom();

  change.addEventListener('click', async () => {
    picking = true;
    drawButtons();
    const picked = await pickFolder(current).catch((err) => {
      console.error('The folder window failed:', err);
      return null;
    });
    picking = false;
    drawButtons();
    // Greyed out, the button lost the focus.
    change.focus();
    if (!picked) return;
    current = picked;
    await checkRoom();
  });

  return new Promise((resolve) => {
    const finish = (answer) => {
      look += 1;
      window.removeEventListener('keydown', onKey, true);
      view.close();
      resolve({ answer, folder: current });
    };
    function onKey(e) {
      // Esc is for the dialog on top. A held Esc's repeats are not: the first
      // press closed a box above this one.
      if (e.key === 'Escape' && !e.repeat && !picking && !isDialogOpenBesides(view.modal)) {
        finish(ANSWER.CANCEL);
      }
    }
    window.addEventListener('keydown', onKey, true);
    copy.addEventListener('click', () => finish(ANSWER.COPY));
    play.addEventListener('click', () => finish(ANSWER.PLAY));
    cancel.addEventListener('click', () => finish(ANSWER.CANCEL));
  });
}

/**
 * Shows the copy of `count` demos. `update(progress)` moves the bar with a
 * `local_copy_progress` event, `close()` takes the window away. Its Cancel
 * button calls `onCancel` once and then waits for the copy to stop.
 */
export function showCopyProgress(count, { onCancel }) {
  const S = STRINGS.LOCAL_COPIES;
  const line = element('div', 'local-copies-status', S.STARTING);
  line.id = 'local-copies-status';
  const bar = element('div', 'progress-bar-container');
  const fill = element('div', 'progress-bar-fill');
  fill.style.width = '0%';
  bar.append(fill);
  const cancel = button('local-copies-cancel-btn', S.CANCEL);
  const buttons = element('div', 'moved-demos-buttons');
  buttons.append(cancel);
  const view = openWindow(S.copyingTitle(count), [line, bar, buttons]);
  let cancelling = false;
  cancel.addEventListener('click', () => {
    cancelling = true;
    cancel.disabled = true;
    line.textContent = S.CANCELLING;
    onCancel();
  });
  return {
    update(p) {
      if (!p) return;
      const percent = p.total_bytes > 0 ? Math.min(100, (100 * p.done_bytes) / p.total_bytes) : 0;
      fill.style.width = `${percent}%`;
      if (!cancelling) line.textContent = progressText(p);
    },
    close: view.close,
  };
}
