// clip_row.js
// A clip in the new look's Clips page as a row: its tick, its kills and name with whose it
// is, its weapons, its status, the day of its take, then the one thing to do next, the ⋯
// for the rest, and the arrow that opens it. As a highlight on Demos (highlight_line.js), a
// press anywhere else on the row opens it too.

import { SPOT } from './clip_batch.js';
import { button, DOWN_ICON, el, icon, onRowPress } from './shell_nodes.js';
import { statusColor } from './status_colors.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

/** A file name with a place to wrap after each `_`: it is one word to the browser. */
function wrapped(className, name) {
  const node = el('span', className);
  node.append(...name.split(/(?<=_)/).flatMap((part, i) => (i ? [document.createElement('wbr'), part] : [part])));
  return node;
}

/** Its kills and name; the demo it is of is in the name's tooltip, and under the open clip. */
function nameCell(view) {
  const cell = el('div', 'clip-open');
  const badge = el('span', 'clip-badge', String(view.kills));
  badge.append(el('small', '', STRINGS.HIGHLIGHTS.KILLS_UNIT));
  badge.title = STRINGS.HIGHLIGHTS.killsTitle(view.kills);
  const text = el('span', 'clip-text');
  const name = wrapped('clip-name', view.name);
  name.title = view.demoName;
  text.append(name, el('span', 'clip-second', view.about));
  if (view.note) text.append(el('span', 'clip-second clip-note', view.note));
  cell.append(badge, text);
  return cell;
}

function statusCell(view) {
  const cell = el('div', 'clip-status');
  const word = el('span', 'clip-first clip-status-word', view.place?.word ?? view.status);
  if (view.place) word.classList.add(`clip-place-${view.place.kind}`);
  else word.style.setProperty('--clip-status', statusColor(view.status));
  if (view.byHand) {
    const mark = el('span', 'status-by-hand-mark', STRINGS.HIGHLIGHTS.STATUS_BY_HAND_MARK);
    mark.title = STRINGS.HIGHLIGHTS.STATUS_BY_HAND_TITLE;
    word.append(' ', mark);
  }
  if (view.takes) word.append(' ', el('span', 'clip-take-count', view.takes));
  cell.append(word);
  if (view.line) {
    const line = el('span', view.line.problem ? 'clip-second clip-line clip-problem' : 'clip-second clip-line', view.line.text);
    cell.append(line);
  }
  view.problems.forEach(({ label, title, muted }) => {
    const problem = el('span', muted ? 'clip-second' : 'clip-second clip-problem', label);
    problem.title = title;
    cell.append(problem);
  });
  return cell;
}

function dayCell({ day }) {
  const cell = el('div', 'clip-day clip-second', day?.text ?? '');
  if (day?.title) cell.title = day.title;
  return cell;
}

function tickBox(view, on) {
  const tick = el('input', 'clip-tick');
  tick.type = 'checkbox';
  tick.disabled = view.locked;
  tick.title = view.locked ? STRINGS.HIGHLIGHTS.SKIPPED_CB_TITLE : S.TICK_TITLE;
  tick.setAttribute('aria-label', S.tick(view.name));
  // Shift ticks a run of clips here, and would select the words between them too.
  tick.addEventListener('mousedown', (e) => { if (e.shiftKey) e.preventDefault(); });
  tick.addEventListener('click', (e) => on.shiftTick(e));
  tick.addEventListener('change', () => on.tick(tick.checked));
  return tick;
}

/** The row's button, if it has something to do, and its ⋯. */
function actionsCell(view, on) {
  const actions = el('div', 'clip-actions');
  if (view.action) {
    const { id, label, title, off } = view.action;
    const action = button('clips-control clip-action', label, { title, onClick: () => { if (!off) on.action(id); } });
    // Greyed but still there for the keyboard, which would lose its place.
    if (off) action.setAttribute('aria-disabled', 'true');
    actions.append(action);
  }
  const more = button('clip-icon-btn clip-more', '⋯', { title: S.moreFor(view.name), onClick: (e) => on.menu(more, e) });
  more.setAttribute('aria-label', S.moreFor(view.name));
  more.setAttribute('aria-haspopup', 'menu');
  actions.append(more);
  return actions;
}

function arrowButton(view, open, onOpen) {
  const arrow = button('clip-icon-btn clip-arrow', undefined, { title: open ? S.LESS_TITLE : S.MORE_TITLE, onClick: () => onOpen() });
  arrow.setAttribute('aria-label', S.moreAbout(view.name));
  arrow.setAttribute('aria-expanded', String(open));
  arrow.append(icon(DOWN_ICON));
  return arrow;
}

/**
 * The row of `view` (clip_view.js); `open`: its details are shown under it. `on` hears
 * tick(e), open({ note }), `note` for a press on the note, action(id) and menu(button, e).
 */
export function clipRow(view, { open, on }) {
  const row = el('div', 'clip-row');
  row.classList.toggle('clip-dimmed', view.dimmed);
  row.classList.toggle('clip-now', view.place?.kind === SPOT.NOW);
  row.append(
    tickBox(view, on), nameCell(view), el('div', 'clip-kills', view.weapons), statusCell(view), dayCell(view),
    actionsCell(view, on), arrowButton(view, open, () => on.open({})),
  );
  onRowPress(row, (e) => on.open({ note: !!e.target.closest('.clip-note') }));
  row.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    on.menu(null, e);
  });
  return row;
}
