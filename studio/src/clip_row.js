// clip_row.js
// A clip in the new look's Clips page as a row: its tick, its kills and name, which
// open its details, its demo, time, kills and status, then the one thing to do next
// and the ⋯ for the rest.

import { SPOT } from './clip_batch.js';
import { button, el } from './shell_nodes.js';
import { statusColor } from './status_colors.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

/** Its two lines, the second left out when it is empty. */
function twoLines(className, first, second) {
  const cell = el('div', className);
  cell.append(el('span', 'clip-first', first));
  if (second) cell.append(el('span', 'clip-second', second));
  return cell;
}

/** A file name with a place to wrap after each `_`: it is one word to the browser. */
function wrapped(className, name) {
  const node = el('span', className);
  node.append(...name.split(/(?<=_)/).flatMap((part, i) => (i ? [document.createElement('wbr'), part] : [part])));
  return node;
}

function nameButton(view, open, onOpen) {
  const toggle = button('clip-open', undefined, { onClick: onOpen });
  toggle.setAttribute('aria-expanded', String(open));
  const badge = el('span', 'clip-badge', String(view.kills));
  badge.append(el('small', '', STRINGS.HIGHLIGHTS.KILLS_UNIT));
  badge.title = STRINGS.HIGHLIGHTS.killsTitle(view.kills);
  const text = el('span', 'clip-text');
  text.append(wrapped('clip-name', view.name), el('span', 'clip-second', view.about));
  if (view.note) text.append(el('span', 'clip-second clip-note', view.note));
  toggle.append(badge, text);
  return toggle;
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
  cell.append(word);
  if (view.line) {
    const line = el('span', view.line.problem ? 'clip-second clip-line clip-problem' : 'clip-second clip-line', view.line.text);
    if (view.line.title) line.title = view.line.title;
    cell.append(line);
  }
  view.problems.forEach(({ label, title, muted }) => {
    const problem = el('span', muted ? 'clip-second' : 'clip-second clip-problem', label);
    problem.title = title;
    cell.append(problem);
  });
  return cell;
}

/**
 * The row of `view` (clip_view.js); `open`: its details are shown under it. `on` hears
 * tick(e), open(), action(id) and menu(button, e).
 */
export function clipRow(view, { open, on }) {
  const row = el('div', 'clip-row');
  row.classList.toggle('clip-dimmed', view.dimmed);
  row.classList.toggle('clip-now', view.place?.kind === SPOT.NOW);
  const tick = el('input', 'clip-tick');
  tick.type = 'checkbox';
  tick.disabled = view.locked;
  tick.title = view.locked ? STRINGS.HIGHLIGHTS.SKIPPED_CB_TITLE : S.TICK_TITLE;
  tick.setAttribute('aria-label', S.tick(view.name));
  tick.addEventListener('click', (e) => on.shiftTick(e));
  tick.addEventListener('change', () => on.tick(tick.checked));

  const demo = el('div', 'clip-demo');
  demo.append(wrapped('', view.demoName));
  demo.classList.toggle('clip-problem', view.demoMissing);
  const time = el('div', 'clip-time', view.time);

  const actions = el('div', 'clip-actions');
  if (view.action) {
    const { id, label, title, off } = view.action;
    const action = button('clips-control clip-action', label, { title, onClick: () => { if (!off) on.action(id); } });
    // Greyed but still there for the keyboard, which would lose its place.
    if (off) action.setAttribute('aria-disabled', 'true');
    actions.append(action);
  }
  const more = button('clips-control clips-icon-btn clip-more', '⋯', { title: S.moreFor(view.name), onClick: (e) => on.menu(more, e) });
  more.setAttribute('aria-label', S.moreFor(view.name));
  more.setAttribute('aria-haspopup', 'menu');
  actions.append(more);

  row.append(tick, nameButton(view, open, on.open), demo, time, twoLines('clip-kills', view.range, view.weapons), statusCell(view), actions);
  row.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    on.menu(null, e);
  });
  return row;
}
