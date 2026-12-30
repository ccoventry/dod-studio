// clip_takes_table.js
// "Takes and renders" in an open clip on the new look's Clips page (clip_details.js): a
// table with a row per take, the newest first, and under each a row per render of it. What
// it was captured with is the take row's tooltip, and a press on its Made with shows the
// same under the row, for the keyboard and a screen. clip_takes_rows.js has the words;
// capture_history.js asks the disk and says when to draw.

import { button, el, icon } from './shell_nodes.js';
import { renderRow, takeRow, takesCount } from './clip_takes_rows.js';
import { withoutBrackets } from './clips_capture_words.js';
import { STRINGS } from './strings.js';

const T = STRINGS.CLIP_TAKES;
const H = STRINGS.CAPTURE_HISTORY;
const COLUMNS = [T.NAME, T.DATE, T.MADE_WITH, T.STATUS];
const VIDEO_ICON = 'M4 5h16v14H4zM8 5v14M16 5v14M4 9.7h4M4 14.3h4M16 9.7h4M16 14.3h4';

/** A button's key: its take's, then what it opens. */
const settingsKey = (takeKey) => `${takeKey}|settings`;

/** What the Codec picker calls `codec`, without what its brackets add. */
function codecName(codec) {
  const option = [...document.querySelector('#render-codec-select').options].find(({ value }) => value === codec);
  return option ? withoutBrackets(option.textContent.trim()) : codec;
}

/** A file or folder name with a place to wrap after each `_` and before its ending. */
function nameCell({ name, notes }, picture) {
  const cell = el('th', 'clip-takes-name');
  cell.scope = 'row';
  if (picture) cell.append(icon(picture));
  const words = el('span', '');
  words.append(...name.split(/(?<=_)|(?=\.\w+$)/).flatMap((part, i) => (i ? [document.createElement('wbr'), part] : [part])));
  cell.append(words);
  notes.forEach(({ text, title }) => {
    const note = el('span', 'clip-takes-note', text);
    if (title) note.title = title;
    cell.append(note);
  });
  return cell;
}

/** The last cell: the way to the folder or the video, where there is one. `key` finds the
 *  button again after the table is drawn anew. */
function openCell({ path, label, title }, key, reveal) {
  const cell = el('td', 'clip-takes-open');
  if (!path) return cell;
  const open = button('clips-control', label, { title, onClick: () => reveal(path) });
  open.dataset.key = key;
  cell.append(open);
  return cell;
}

/** Runs `draw`, which makes `node`'s table anew, and gives the focus back to the same
 *  button, or to its take's Made with when that one is gone. Whether the focus is where it
 *  was: a take that is gone too has none to give it to. */
export function keepFocus(node, draw) {
  const had = node.contains(document.activeElement);
  const key = had && document.activeElement.dataset.key;
  draw();
  if (!key) return !had;
  const at = (wanted) => [...node.querySelectorAll('[data-key]')].find((one) => one.dataset.key === wanted);
  const now = at(key) ?? at(settingsKey(key.split('|')[0]));
  now?.focus({ preventScroll: true });
  return !!now;
}

/**
 * @param {object} app  reveal(path) shows a folder or a video in Explorer, and
 *   runningOf(takeKey) lists the renders of a take that run now, by when they started.
 * @returns {(list: HTMLElement, lines: object[]) => void}  draws capture_history_logic.js's
 *   describeCapture() lines into `list`.
 */
export function createTakesTable({ reveal, runningOf }) {
  // The takes whose settings are shown under them, for as long as the page is there: the
  // disk's answer, and a clip opened again, draw the table anew.
  const settingsOpen = new Set();

  /** The take's Made with, which shows its settings in the row under it. */
  function settingsButton(row, line, under) {
    const made = button('clip-takes-made', row.madeWith, { title: row.settings });
    made.dataset.key = settingsKey(line.takeKey);
    const sync = () => {
      const open = settingsOpen.has(line.takeKey);
      under.hidden = !open;
      made.setAttribute('aria-expanded', String(open));
    };
    made.addEventListener('click', () => {
      if (!settingsOpen.delete(line.takeKey)) settingsOpen.add(line.takeKey);
      sync();
    });
    sync();
    return made;
  }

  function takeRows(line) {
    const body = el('tbody', 'clip-takes-take');
    body.dataset.takeKey = line.takeKey;
    body.dataset.takeStatus = line.status;
    const row = takeRow(line, new Date());
    const under = el('tr', 'clip-takes-settings');
    const words = el('td', '', row.settings);
    words.colSpan = COLUMNS.length + 1;
    under.append(words);

    const take = el('tr', 'clip-takes-row');
    take.classList.toggle('clip-takes-gone', row.gone);
    take.title = row.settings;
    const made = el('td');
    made.append(settingsButton(row, line, under));
    const status = el('td', '', row.status);
    if (row.statusTitle) status.title = row.statusTitle;
    take.append(
      nameCell(row), el('td', '', row.date), made, status,
      openCell({ path: row.folder, label: H.OPEN_FOLDER, title: H.OPEN_FOLDER_TITLE }, `${line.takeKey}|folder`, reveal),
    );
    const running = runningOf(line.takeKey);
    body.append(take, under, ...line.renders.map((render) => videoRow(render, line, running.includes(render.attempt.started_unix_ms))));
    return body;
  }

  function videoRow(render, line, running) {
    const row = renderRow(render, { codecName, now: new Date(), running });
    const video = el('tr', 'clip-takes-row clip-takes-video');
    video.classList.toggle('clip-takes-gone', row.gone);
    video.append(
      nameCell(row, VIDEO_ICON), el('td', '', row.date), el('td', '', row.madeWith), el('td', row.problem ? 'clip-problem' : '', row.status),
      openCell({ path: row.video, label: STRINGS.CLIPS_PAGE.SHOW_VIDEO, title: H.OPEN_VIDEO_TITLE }, `${line.takeKey}|${row.key}`, reveal),
    );
    return video;
  }

  return (list, lines) => {
    const heading = el('div', 'clip-takes-heading');
    heading.append(el('span', 'highlights-label', T.TITLE), el('span', 'clip-takes-count', takesCount(lines)));
    const table = el('table', 'clip-takes-table');
    table.setAttribute('aria-label', T.TITLE);
    const head = el('thead');
    const names = el('tr');
    names.append(...COLUMNS.map((name) => {
      const cell = el('th', '', name);
      cell.scope = 'col';
      return cell;
    }), el('td'));
    head.append(names);
    table.append(head, ...lines.map(takeRows));
    keepFocus(list, () => list.replaceChildren(heading, table));
  };
}
