// clips_table.js
// The new look's Clips page's list: a row per clip (clip_row.js), the open one's details
// under its row. A row is drawn again only when what it says changed, and a render's
// progress, which comes several times a second, is written into the row that is there, so
// it never takes a button away from under a press, and a list of hundreds stays quick.

import { el } from './shell_nodes.js';
import { clipRow } from './clip_row.js';
import { shiftTickStreaks } from './streak_range_tick.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

/** The caret's place in a text box, or null: a number box or a button has none to read. */
const caretOf = (box) => (box.selectionStart == null ? null : [box.selectionStart, box.selectionEnd]);

/**
 * @param {HTMLElement} list
 * @param {object} app  details (clip_details.js), same (queue_same_highlights.js),
 *   onOpen() when a clip is opened, onTick(streaks) after ticks changed,
 *   onAction(clip, id), onMenu(clip, { at, byKey, onClose }).
 */
export function createClipsTable(list, { details, same, onOpen, onTick, onAction, onMenu }) {
  /** streak -> { item, row, from, clip } for the rows in the page. */
  let drawn = new Map();
  /** The same for every row drawn so far, so one a filter hid comes back as it was. */
  const made = new WeakMap();
  let openStreak = null;
  let redraw = () => {};

  function handlers(entry) {
    const { streak } = entry.clip;
    return {
      shiftTick(e) {
        const boxes = [...drawn.values()].map((other) => ({ streak: other.clip.streak, cb: other.row.querySelector('.clip-tick') }));
        shiftTickStreaks(boxes, streak, e, { same, afterChange: () => {} });
      },
      tick(on) {
        streak.selected = on;
        onTick();
      },
      open({ note = false }) {
        openStreak = openStreak === streak ? null : streak;
        if (openStreak) onOpen();
        redraw();
        if (note && openStreak) details.focusNote();
      },
      action: (id) => onAction(entry.clip, id),
      menu(toggle, e) {
        const box = toggle?.getBoundingClientRect();
        // Its dots stay while its menu is there (clips_page.css).
        const { classList } = entry.item;
        classList.add('clip-has-menu');
        onMenu(entry.clip, {
          at: box ? { x: box.left, y: box.bottom + 4 } : { x: e.clientX, y: e.clientY }, byKey: !!toggle && e.detail === 0,
          onClose: () => classList.remove('clip-has-menu'),
        });
      },
    };
  }

  /** Puts `row` in place of the entry's, with the focus on the same control. */
  function swapRow(entry, row) {
    const at = entry.row?.contains(document.activeElement) ? document.activeElement.className : null;
    if (entry.row) entry.row.replaceWith(row);
    else entry.item.prepend(row);
    entry.row = row;
    if (at) [...row.querySelectorAll('button, input')].find((node) => node.className === at)?.focus({ preventScroll: true });
  }

  function drawOne(clip, view) {
    const entry = made.get(clip.streak) ?? { item: el('div', 'clip-item'), row: null, from: '' };
    made.set(clip.streak, entry);
    entry.clip = clip;
    const open = clip.streak === openStreak;
    const live = view.line?.live ? view.line.text : null;
    // An open clip's note is in its box.
    const said = open ? { ...view, note: '' } : view;
    const from = JSON.stringify([live === null ? said : { ...said, line: 'live' }, open]);
    if (entry.from !== from) {
      entry.item.setAttribute('role', 'listitem');
      entry.item.classList.toggle('clip-is-open', open);
      swapRow(entry, clipRow(said, { open, on: handlers(entry) }));
      entry.from = from;
    }
    if (live !== null) entry.row.querySelector('.clip-line').textContent = live;
    entry.row.querySelector('.clip-tick').checked = clip.streak.selected === true;
    const inside = entry.item.children[1];
    const wanted = open ? details.of(clip, { opened: !inside }) : undefined;
    if (inside !== wanted) {
      inside?.remove();
      if (wanted) entry.item.append(wanted);
    }
    if (wanted) details.settleFocus(entry.row.querySelector('.clip-arrow'));
    return entry;
  }

  /** Runs `move`, and gives the focus and the caret back to the box that had them: one
   *  that is moved loses them. */
  function keepFocus(move) {
    const box = document.activeElement;
    const inList = list.contains(box);
    const caret = inList ? caretOf(box) : null;
    move();
    if (!inList || box === document.activeElement || !list.contains(box)) return;
    box.focus({ preventScroll: true });
    if (caret) box.setSelectionRange(...caret);
  }

  /** Draws `clips` in order; `viewOf(clip)` is clip_view.js's. */
  function draw(clips, viewOf) {
    redraw = () => draw(clips, viewOf);
    const next = new Map(clips.map((clip) => [clip.streak, drawOne(clip, viewOf(clip))]));
    drawn.forEach((entry, streak) => {
      if (next.has(streak)) return;
      entry.item.remove();
      // Its details too: they are how the next draw knows that it was closed.
      entry.item.children[1]?.remove();
    });
    // In place unless the order changed: a moved row loses its focus and its hover.
    keepFocus(() => {
      let at = 0;
      next.forEach(({ item }) => {
        if (list.children[at] !== item) list.insertBefore(item, list.children[at] ?? null);
        at += 1;
      });
    });
    drawn = next;
  }

  /** Opens `streak`'s details, drawn with the next draw(), which must list it, and
   *  brings its row into sight then. */
  function openOn(streak) {
    openStreak = streak;
    onOpen();
    requestAnimationFrame(() => {
      const row = drawn.get(streak)?.row;
      row?.scrollIntoView({ block: 'start' });
      row?.querySelector('.clip-arrow').focus({ preventScroll: true });
    });
  }

  list.setAttribute('role', 'list');
  list.setAttribute('aria-label', S.LIST_LABEL);
  return { draw, openStreak: () => openStreak, close: () => { openStreak = null; }, openOn };
}
