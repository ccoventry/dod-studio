// highlight_open_parts.js
// What an open highlight on the new look's Demos page (highlight_line.js) and an open clip
// on its Clips page (clip_details.js) both have: the kills with their times, which of them
// to clip, the note, and the same highlight in another copy of its demo. Each is made once
// and brought up to date where it stands, so what is typed in it keeps its focus and caret.
// Their looks are highlights_side.css's.

import { button, el } from './shell_nodes.js';
import { wireKillRange, wireNote } from './highlight_fields.js';
import { killRows } from './highlight_line_logic.js';
import { wireUseOnBoth } from './same_highlight_rows.js';
import { isRangeModified } from './take_index.js';
import { STRINGS } from './strings.js';

const S = STRINGS.HIGHLIGHTS_SIDE;
const H = STRINGS.HIGHLIGHTS;

function killBox(className, label) {
  const box = el('input', className);
  box.type = 'number';
  box.min = 1;
  box.setAttribute('aria-label', label);
  return box;
}

/** Every kill with its time; those the clip leaves out are greyed. */
export function drawKills(list, streak, tickrate) {
  list.replaceChildren(...killRows(streak, tickrate).map(({ time, weapon, kept }) => {
    const kill = el('li', kept ? '' : 'highlights-kill-out');
    kill.append(el('span', 'highlights-kill-time', time), weapon);
    if (!kept) {
      kill.title = S.KILL_OUT_TITLE;
      // The line through it says so to the eye alone.
      kill.append(el('span', 'highlights-unseen', S.KILL_OUT_TITLE));
    }
    return kill;
  }));
}

/** Which kills to clip: Highlight Details' two boxes and its reset. `onChange()` after a
 *  change made here; `refresh()` brings in one made elsewhere, and leaves alone a number
 *  that is being typed. `nextBox()` is what a Tab goes to after them. */
export function buildRange(streak, onChange, nextBox) {
  const last = Math.max((streak.kills || []).length, 1);
  const from = killBox('kr-start-input', H.KILL_RANGE_FIRST);
  const to = killBox('kr-end-input', H.KILL_RANGE_LAST);
  [from, to].forEach((box) => { box.max = last; });
  const reset = button('kr-reset-btn', '↺', { title: H.KR_RESET_TITLE });
  reset.setAttribute('aria-label', H.KR_RESET_TITLE);
  const node = el('div', 'highlights-field highlights-range');
  const boxes = el('span', 'highlights-range-boxes');
  boxes.append(from, S.RANGE_TO, to, reset);
  node.append(el('span', 'highlights-label', S.CLIP_THESE), boxes);
  const range = () => `${streak.start_index}-${streak.end_index}`;
  let drawn = '';
  let tabbed = false;
  to.addEventListener('keydown', (e) => { tabbed = e.key === 'Tab' && !e.shiftKey; });
  // The change that Tab makes comes first.
  to.addEventListener('blur', () => { tabbed = false; });
  const draw = () => {
    drawn = range();
    from.value = streak.start_index + 1;
    to.value = streak.end_index + 1;
    const cut = isRangeModified(streak);
    if (!cut && document.activeElement === reset) from.focus({ preventScroll: true });
    // Out of sight in its place: what is under it stays put while it is pressed.
    reset.disabled = !cut;
  };
  wireKillRange(node, streak, () => {
    draw();
    // That Tab was on its way to the reset, which just went.
    if (tabbed && reset.disabled) setTimeout(() => { if (document.activeElement === document.body) nextBox().focus(); });
    onChange();
  });
  return { node, refresh: () => { if (drawn !== range()) draw(); } };
}

/** Scrolls the whole of a focused box into sight. The browser does so for its caret alone,
 *  which can leave its lower edge under the page's bottom line. */
export const bringIntoSight = (box) => box.scrollIntoView({ block: 'nearest' });

/** Brings each box under `node` that a Tab goes to into sight as a whole. */
export function keepInSight(node) {
  node.addEventListener('keyup', ({ key, target }) => {
    if (key === 'Tab' && target.matches('input, textarea')) bringIntoSight(target);
  });
}

/** The note's box, `onTyped()` shortly after typing stops, and `refresh()` for a note
 *  written elsewhere, in the game's own form or for both copies. */
export function buildNote(streak, onTyped) {
  const node = el('label', 'highlights-field highlights-note-field');
  const box = el('textarea', 'streak-notes-input');
  box.rows = 1;
  box.placeholder = H.NOTES_PLACEHOLDER;
  node.append(el('span', 'highlights-label', S.NOTE), box);
  wireNote(node, streak, onTyped);
  return {
    node,
    box,
    refresh() {
      const note = streak.notes || '';
      if (box.value !== note) box.value = note;
    },
  };
}

/**
 * The line of the same highlight in another copy of its demo, with Use on both where the
 * two differ. `onChanged()` runs after that and its Undo, `focusAfter()` is the box the
 * focus goes to when the button it was on goes.
 * @returns {{ node: HTMLElement, refresh: Function }}  refresh(wordsFor) with what the line
 *   says, as HTML, for the other copy it differs from, or null for none.
 */
export function buildSameLine({ demo, streak, same, onChanged, focusAfter }) {
  const node = el('div', 'same-highlight-slot');
  let noted = { words: '', other: null };
  return {
    node,
    refresh(wordsFor) {
      const conflict = same.conflictOf(streak);
      const words = wordsFor(conflict);
      // The same words can be of another copy: a rescan of its demo makes a new one.
      if (words === noted.words && conflict?.other === noted.other) return;
      noted = { words, other: conflict?.other };
      if (node.contains(document.activeElement)) focusAfter().focus({ preventScroll: true });
      node.innerHTML = words;
      wireUseOnBoth(node, { streak, demo, conflict, stillInQueue: (s) => same.holds(s), onChanged });
    },
  };
}
