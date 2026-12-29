// demo_card.js
// A demo in the new look's list, as a card: its whole file name and length, then who
// recorded it, its map, how many highlights it has and their Review marks, then what is
// wrong with it, if anything. The card is today's row (master_pane.js,
// queue_group_row.js) laid out again: its tick box, warnings and buttons are the
// row's own, moved, so they work and update as they do there, and the count
// cells, the bin and the group's own name stay in the row, hidden (demos_page.css);
// the row's menu presses the bin.

import { button, el } from './shell_nodes.js';
import { lengthSecs, recorderText, workTitle } from './demos_page_logic.js';
import { describeTrackedReasons, queueRecorderOf } from './master_pane.js';
import { countsSpan } from './queue_counts.js';
import { queueTotals } from './queue_totals.js';
import { fileNameOf } from './path_display.js';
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

/** Who recorded `demos`, one half's parts, their map and how many highlights they have;
 *  at its end the highlights' Review marks, in the order the line over the cards has them. */
function whoLine(demos, totals) {
  const [demo] = demos;
  const recorder = demos.map(queueRecorderOf).find(Boolean) ?? null;
  const who = el('span', recorder ? 'demo-card-recorder' : '', recorderText(demo, recorder));
  if (recorder) who.title = S.recordedBy(who.textContent);
  const facts = el('span', 'demo-card-facts');
  const highlights = el('span', 'demo-card-highlights', S.highlights(totals.highlights));
  const work = workTitle({ totals, reasons: [...new Set(demos.flatMap(describeTrackedReasons))] });
  if (work) {
    highlights.title = work;
    // Pointed at, or said by a screen reader.
    highlights.setAttribute('role', 'img');
    highlights.setAttribute('aria-label', `${highlights.textContent}. ${work}`);
  }
  facts.append(who, ' · ', el('span', 'demo-card-map', String(demo.map_name || '').trim() || STRINGS.WORKSPACE.GROUP_NO_MAP), ' · ', highlights);
  const line = el('div', 'demo-card-who');
  line.append(facts);
  if (totals.highlights) line.append(countsSpan(totals.review, { label: STRINGS.WORKSPACE.TABLE_HEADER_REVIEW }));
  return line;
}

/** `node`'s file name with a place to wrap after each `_`: a name is one word to
 *  the browser, which would cut it wherever the line ends. */
export function wrapAtUnderscores(node) {
  const parts = node.textContent.split(/(?<=_)/);
  node.replaceChildren(...parts.flatMap((part, i) => (i ? [document.createElement('wbr'), part] : [part])));
}

function warning({ text, title }) {
  const node = el('span', 'demo-card-warning', text);
  node.title = title;
  return node;
}

function cardText({ outside, better }) {
  if (!outside) return STRINGS.BETTER_COPY.CARD;
  return better.driveGone ? STRINGS.BETTER_COPY.CARD_DRIVE_GONE : STRINGS.BETTER_COPY.CARD_OUTSIDE;
}

/**
 * @param {object} app  crashedMap(demo) `{ text, title }` for a demo on a map the game
 *   crashed on, or null, and betterOf(demo) better_copy.js's or outside_copy.js's answer for one
 *   that has a better copy, or null.
 * @returns {{ demoRow: Function, groupRow: Function }}  master_pane.js's setQueueLook's.
 */
export function createDemoCards({ crashedMap, betterOf }) {
  /** Lays `tr` out as the card of `demos`; `name` is its file's element, and
   *  `rest` what else of the name cell the card shows, in order. `secs` as topLine's. */
  function layOut(tr, { demos, same, name, rest, secs }) {
    const cell = tr.querySelector('.queue-name-cell');
    const crashed = crashedMap(demos[0]);
    const line = el('div', 'demo-card-line');
    line.append(...(crashed ? [warning(crashed)] : []), ...rest);
    // The first part's that has one; the open half names each (better_copy_notice.js).
    const found = demos.map(betterOf).find(Boolean);
    if (found) line.append(warning({ text: cardText(found), title: STRINGS.BETTER_COPY.cardTitle(fileNameOf(found.better.path)) }));
    const file = el('div', 'demo-card-file');
    file.append(...name);
    wrapAtUnderscores(name.at(-1));
    // Today's inline layout: the card has its own.
    cell.removeAttribute('style');
    cell.prepend(topLine(tr, file, { name: demos[0].name || demos[0].path, secs }), whoLine(demos, queueTotals(demos, same)), line);
    tr.classList.add('demo-card');
  }

  return {
    demoRow(tr, { demo, part, same }) {
      const cell = tr.querySelector('.queue-name-cell');
      const [name, ...rest] = cell.children;
      name.removeAttribute('style');
      // What it says is on the card's number of highlights, with this look's name for Clear.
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
