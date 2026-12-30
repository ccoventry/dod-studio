// clip_takes_table.js
// "Takes and renders" in an open clip on the new look's Clips page (clip_details.js): a
// table with a row for the newest take and under it a row per render of it. The takes before
// it fold into one line (clip_takes_folded.js), which shows them the same way. What
// it was captured with is the take row's tooltip, and a press on its Made with shows the
// same under the row, for the keyboard and a screen. Each take has its own Render, which
// the clip's row has for the newest one only. clip_takes_rows.js has the words;
// capture_history.js asks the disk and says when to draw.

import { button, el, icon } from './shell_nodes.js';
import { foldTakes, renderRow, takeRow, takeWork } from './clip_takes_rows.js';
import { withoutBrackets } from './clips_capture_words.js';
import { FOLDED_KEY } from './clip_takes_folded.js';
import { STRINGS } from './strings.js';

const T = STRINGS.CLIP_TAKES;
const S = STRINGS.CLIPS_PAGE;
const COLUMNS = [T.NAME, T.DATE, T.MADE_WITH, T.STATUS];
const FOLDER_ICON = 'M3 6h6l2 2h10v11H3z';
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

/** A small folder that opens `path`. `key` finds it again after the table is drawn anew. */
function folderButton(path, name, key, reveal) {
  const open = button('clip-icon-btn', undefined, { title: name, onClick: () => reveal(path) });
  open.setAttribute('aria-label', name);
  open.append(icon(FOLDER_ICON));
  open.dataset.key = key;
  return open;
}

/** Runs `draw`, which makes `node`'s table anew, and gives the focus back to the same
 *  button, or to its take's Made with when that one is gone, or to the line its take is
 *  folded into. Whether the focus is where it was: a take that is gone too has none to
 *  give it to. */
export function keepFocus(node, draw) {
  const had = node.contains(document.activeElement);
  const key = had && document.activeElement.dataset.key;
  draw();
  if (!key) return !had;
  const at = (wanted) => [...node.querySelectorAll('[data-key]')].find((one) => one.dataset.key === wanted && !one.closest('[hidden]'));
  const now = at(key) ?? at(settingsKey(key.split('|')[0])) ?? at(FOLDED_KEY);
  now?.focus({ preventScroll: true });
  return !!now;
}

/**
 * @param {object} app  reveal(path) shows a folder or a video in Explorer, runningOf(takeKey)
 *   lists the renders of a take that run now, by when they started, workOf(takeKey) says
 *   what its renders are doing (takeWork()'s), onAction(takeKey, id) hears its button, and
 *   foldedTakes (clip_takes_folded.js) is the line of the others.
 * @returns {{ draw: (list: HTMLElement, lines: object[]) => void, refresh: (node: HTMLElement) => void }}
 *   draw() puts capture_history_logic.js's describeCapture() lines into `list`. refresh()
 *   writes what the renders are doing into the table that is in `node`, where it stands.
 */
export function createTakesTable({ reveal, runningOf, workOf, onAction, foldedTakes }) {
  /** What refresh() runs for a table, one per take and one for the line of the others. */
  const refreshers = new WeakMap();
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

  /** The take's Status and its button, kept as they are now by the function it returns. */
  function workCells(line) {
    const status = el('td');
    const press = button('clips-control', undefined, { onClick: () => { if (!action.off) onAction(line.takeKey, action.id); } });
    press.dataset.key = `${line.takeKey}|render`;
    let action = null;
    const refresh = () => {
      const now = takeWork(line, workOf(line.takeKey));
      action = now.action;
      if (status.textContent !== now.status) status.textContent = now.status;
      // An empty one would hide the row's.
      if (now.statusTitle) status.title = now.statusTitle;
      else status.removeAttribute('title');
      status.classList.toggle('clip-problem', now.problem);
      press.hidden = !action;
      if (!action) return;
      if (press.textContent !== action.label) press.textContent = action.label;
      press.title = action.title;
      // Greyed but still there for the keyboard, which would lose its place.
      press.setAttribute('aria-disabled', String(!!action.off));
    };
    refresh();
    return { status, press, refresh };
  }

  function takeRows(line, takeRefreshers) {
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
    const work = workCells(line);
    takeRefreshers.push(work.refresh);
    const buttons = el('td', 'clip-takes-buttons');
    buttons.append(work.press);
    if (row.folder) buttons.append(folderButton(row.folder, S.OPEN_TAKE, `${line.takeKey}|folder`, reveal));
    take.append(nameCell(row), el('td', '', row.date), made, work.status, buttons);
    const running = runningOf(line.takeKey);
    body.append(take, under, ...line.renders.map((render) => videoRow(render, line, running.includes(render.attempt.started_unix_ms))));
    return body;
  }

  function videoRow(render, line, running) {
    const row = renderRow(render, { codecName, now: new Date(), running });
    const video = el('tr', 'clip-takes-row clip-takes-video');
    video.classList.toggle('clip-takes-gone', row.gone);
    const buttons = el('td', 'clip-takes-buttons');
    if (row.video) buttons.append(folderButton(row.video, S.SHOW_VIDEO, `${line.takeKey}|${row.key}`, reveal));
    video.append(nameCell(row, VIDEO_ICON), el('td', '', row.date), el('td', '', row.madeWith), el('td', row.problem ? 'clip-problem' : '', row.status), buttons);
    return video;
  }

  function draw(list, lines) {
    const heading = el('div', 'clip-takes-heading');
    heading.append(el('span', 'highlights-label', T.TITLE));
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
    const takeRefreshers = [];
    const { main, folded } = foldTakes(lines);
    const rows = (line) => takeRows(line, takeRefreshers);
    table.append(head, rows(main));
    if (folded.length) {
      const others = foldedTakes.build(lines, { columns: COLUMNS.length, bodies: folded.map(rows) });
      takeRefreshers.push(others.refresh);
      table.append(others.node, ...others.bodies);
    }
    keepFocus(list, () => list.replaceChildren(heading, table));
    refreshers.set(list, takeRefreshers);
  }

  return { draw, refresh: (node) => node.childNodes.forEach((list) => refreshers.get(list)?.forEach((refresh) => refresh())) };
}
