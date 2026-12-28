// demo_card.js
// A demo in the new look's list, as a card: its whole file name and length, who
// recorded it and its map, then its counts as today's columns have them. The card is today's row (master_pane.js,
// queue_group_row.js) laid out again: its tick box, warnings and buttons are the
// row's own, moved, so they work and update as they do there, and the count
// cells, the bin and the group's own name stay in the row, hidden (demos_page.css);
// the row's menu presses the bin.

import { button, el } from './shell_nodes.js';
import { lengthSecs, recorderText } from './demos_page_logic.js';
import { describeTrackedReasons, queueRecorderOf } from './master_pane.js';
import { countsSpan } from './queue_counts.js';
import { queueTotals } from './queue_totals.js';
import { trackedBadge } from './queue_tracked_badge.js';
import { clockLong } from './time_format.js';
import { STRINGS } from './strings.js';

const S = STRINGS.DEMOS_PAGE;

/** The ⋯ that opens the row's own right-click menu, under itself. */
function menuButton(tr, name) {
  const more = button('demo-card-menu', '⋯', { title: S.moreFor(name) });
  more.setAttribute('aria-label', S.moreFor(name));
  more.setAttribute('aria-haspopup', 'menu');
  more.addEventListener('click', (e) => {
    e.stopPropagation(); // do not select the row
    // Pressed by key: the row's own Menu key, which starts on the first item.
    if (e.detail === 0) {
      tr.dispatchEvent(new KeyboardEvent('keydown', { key: 'ContextMenu', bubbles: true, cancelable: true }));
      return;
    }
    const box = more.getBoundingClientRect();
    tr.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: box.left, clientY: box.bottom }));
  });
  return more;
}

/** `file` holds the file's name; `name` is what the ⋯ calls the demo; `secs`: how long it
 *  plays, or null for no length. */
function topLine(tr, file, { name, secs }) {
  const top = el('div', 'demo-card-top');
  top.append(file);
  if (secs !== null) {
    const length = el('span', 'demo-card-length', clockLong(secs));
    length.title = S.LENGTH_TITLE;
    top.append(length);
  }
  top.append(menuButton(tr, name));
  return top;
}

/** Who recorded `demos`, one half's parts, then their map. */
function whoLine(demos) {
  const [demo] = demos;
  const recorder = demos.map(queueRecorderOf).find(Boolean) ?? null;
  const who = el('span', recorder ? 'demo-card-recorder' : '', recorderText(demo, recorder));
  if (recorder) who.title = S.recordedBy(who.textContent);
  const line = el('div', 'demo-card-who');
  line.append(who, ' · ', el('span', 'demo-card-map', String(demo.map_name || '').trim() || STRINGS.WORKSPACE.GROUP_NO_MAP));
  return line;
}

/** `node`'s file name with a place to wrap after each `_`: a name is one word to
 *  the browser, which would cut it wherever the line ends. */
function wrapAtUnderscores(node) {
  const parts = node.textContent.split(/(?<=_)/);
  node.replaceChildren(...parts.flatMap((part, i) => (i ? [document.createElement('wbr'), part] : [part])));
}

/** A demo's counts, `totals` (queue_totals.js): the highlights and their Review marks, as
 *  the list's key (demos_page.js) heads them, then what is selected and which status the
 *  highlights have, where any are. */
function countWords(totals) {
  const W = STRINGS.WORKSPACE;
  const nodes = [el('span', 'demo-card-highlights', S.highlights(totals.highlights)), countsSpan(totals.review, { label: W.TABLE_HEADER_REVIEW })];
  if (totals.selected) {
    const selected = el('span', 'demo-card-selected', S.selected(totals.selected));
    selected.title = S.SELECTED_TITLE;
    nodes.push(selected);
  }
  const status = totals.status.filter((part) => part.count);
  if (status.length) nodes.push(countsSpan(status, { label: W.TABLE_HEADER_STATUS, letters: true }));
  nodes.forEach((node) => node.classList.add('demo-card-word'));
  return nodes;
}

function crashChip({ text, title }) {
  const node = el('span', 'demo-card-word demo-card-warning', text);
  node.title = title;
  return node;
}

/**
 * @param {object} app  crashedMap(demo) `{ text, title }` for a demo on a map the game
 *   crashed on, or null.
 * @returns {{ demoRow: Function, groupRow: Function }}  master_pane.js's setQueueLook's.
 */
export function createDemoCards({ crashedMap }) {
  /** Lays `tr` out as the card of `demos`; `name` is its file's element, and
   *  `rest` what else of the name cell the card shows, in order. `secs` as topLine's. */
  function layOut(tr, { demos, same, name, rest, secs }) {
    const cell = tr.querySelector('.queue-name-cell');
    const crashed = crashedMap(demos[0]);
    const line = el('div', 'demo-card-line');
    line.append(...countWords(queueTotals(demos, same)), ...(crashed ? [crashChip(crashed)] : []), ...rest);
    const file = el('div', 'demo-card-file');
    file.append(...name);
    wrapAtUnderscores(name.at(-1));
    const reasons = [...new Set(demos.flatMap(describeTrackedReasons))];
    if (reasons.length) {
      const badge = trackedBadge(S.workTitle(reasons));
      badge.setAttribute('role', 'img');
      badge.setAttribute('aria-label', badge.title);
      file.append(badge);
    }
    // Today's inline layout: the card has its own.
    cell.removeAttribute('style');
    cell.prepend(topLine(tr, file, { name: demos[0].name || demos[0].path, secs }), whoLine(demos), line);
    tr.classList.add('demo-card');
  }

  return {
    demoRow(tr, { demo, part, same }) {
      const cell = tr.querySelector('.queue-name-cell');
      const [name, ...rest] = cell.children;
      name.removeAttribute('style');
      // The card's own is beside the name, and names this look's Clear.
      const badge = cell.querySelector('.queue-tracked-badge');
      badge?.remove();
      const buttons = cell.querySelector('.queue-missing-actions');
      layOut(tr, { demos: [demo], same, secs: lengthSecs([demo]), name: [name], rest: rest.filter((node) => node !== badge && node !== buttons) });
      tr.classList.toggle('demo-card-gone', !!demo.missing);
      tr.classList.toggle('demo-card-part', !!part);
    },

    groupRow(tr, { view, shown, same }) {
      tr.querySelector('.demo-group-cb').title = S.PARTS_TICK_TITLE; // Today's names a button this look has in a menu.
      const [toggle, name, ...rest] = tr.querySelector('.queue-name-cell').children;
      name.removeAttribute('style');
      // The whole recording's, whichever parts a filter shows; a part that isn't in the queue has no length here.
      const secs = view.parts.length === view.count ? lengthSecs(view.parts) : null;
      layOut(tr, { demos: shown, same, secs, name: [toggle, name], rest });
    },
  };
}
