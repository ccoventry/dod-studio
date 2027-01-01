// highlight_line.js
// A highlight on the new look's Demos page, in place of Highlight Details' card: one line
// with what it is, Watch, and Keep, Maybe or Skip. Its arrow opens the rest under it:
// every kill, which of them to clip, the note, and the way to its clip. What happens to a
// clip after that (its name, its status, its takes, its capture) is on the Clips page.

import { changedSinceCapture } from './captured_range.js';
import { button, el, icon } from './shell_nodes.js';
import { onMenuAsked } from './context_menu.js';
import { wireKillRange, wireNote } from './highlight_fields.js';
import { clipWord, cutText, killRows, tickOffer, weaponsText } from './highlight_line_logic.js';
import { highlightTagsHtml } from './highlight_tags.js';
import { highlightDurationSeconds, highlightStartSeconds } from './highlight_time.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { createMarkWords } from './mark_words.js';
import { afterMove } from './press_wait.js';
import { sameHighlightNote } from './same_highlight_notes.js';
import { handTickTitle, rowDim, wireUseOnBoth } from './same_highlight_rows.js';
import { statusColor } from './status_colors.js';
import { isRangeModified, isSkipped, setCuration } from './take_index.js';
import { clockFloor, durationText } from './time_format.js';
import { wireTryButtons } from './watch_in_game_cell.js';
import { isTryBusy } from './watch_in_game_logic.js';
import { STRINGS } from './strings.js';

const S = STRINGS.HIGHLIGHTS_SIDE;
const H = STRINGS.HIGHLIGHTS;
const DOWN_ICON = 'M7 10l5 5 5-5';
// What a line is made of once: with any other of them it is another line.
const ROW_KEYS = ['streak', 'part', 'rowNum', 'showPlayer', 'partChip'];

/** Shows `text` in `node`, which is gone while there is none. */
function say(node, text) {
  node.textContent = text;
  node.hidden = !text;
}

/** Writes `text` in `node` only when it says something else: written again, a word that
 *  is selected to be copied is no longer selected. */
function write(node, text) {
  if (node.textContent !== text) node.textContent = text;
}

function killBox(className, label) {
  const box = el('input', className);
  box.type = 'number';
  box.min = 1;
  box.setAttribute('aria-label', label);
  return box;
}

/** Every kill with its time; those the clip leaves out are greyed. */
function drawKills(list, streak, tickrate) {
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
 *  that is being typed. */
function buildRange(streak, onChange) {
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
    onChange();
  });
  return { node, refresh: () => { if (drawn !== range()) draw(); } };
}

/** Scrolls the whole of a focused box into sight. The browser does so for its caret alone,
 *  which can leave its lower edge under the page's bottom line. */
const bringIntoSight = (box) => box.scrollIntoView({ block: 'nearest' });

/** The note's box, `onTyped()` shortly after typing stops, and `refresh()` for a note
 *  written elsewhere, in the game's own form or for both copies. */
function buildNote(streak, onTyped) {
  const node = el('label', 'highlights-field highlights-note-field');
  const box = el('textarea', 'streak-notes-input');
  box.rows = 1;
  box.placeholder = H.NOTES_PLACEHOLDER;
  node.append(el('span', 'highlights-label', S.NOTE), box);
  wireNote(node, streak, onTyped);
  return {
    node,
    refresh() {
      const note = streak.notes || '';
      if (box.value !== note) box.value = note;
    },
  };
}

/**
 * The way from a highlight to its clip: Open in Clips, or a tick for the next capture,
 * which puts one that isn't kept there too.
 * @param {object} row  detail_pane.js's
 * @param {object} on  open() and setTick(on)
 */
function buildClipLine({ streak, same }, { clipOf, on }) {
  const node = el('div', 'highlights-clip-line');
  const words = el('span');
  const open = button('highlights-link', S.OPEN_IN_CLIPS, { onClick: on.open });
  const tick = button('highlights-control', S.TICK_FOR_CAPTURE, { onClick: () => on.setTick(true) });
  const untick = button('highlights-link', S.UNTICK, { onClick: () => on.setTick(false) });
  node.append(words, tick, open, untick);
  return {
    node,
    refresh() {
      const had = node.contains(document.activeElement);
      const clip = clipOf();
      const offer = tickOffer(streak, clip);
      const without = isSkipped(streak) ? H.SKIPPED_CB_TITLE : '';
      say(words, offer === 'untick' ? S.THERE_BY_TICK : (clip ? S.ITS_CLIP : without));
      open.hidden = !clip;
      untick.hidden = offer !== 'untick';
      tick.hidden = offer !== 'tick';
      tick.title = handTickTitle(same, streak) || S.TICK_FOR_CAPTURE_TITLE;
      // The button pressed gave way to the others.
      if (had && document.activeElement === document.body) [...node.querySelectorAll('button')].find((b) => !b.hidden)?.focus({ preventScroll: true });
    },
  };
}

/**
 * @param {object} app  clipOf(demo, streak) clips_page_logic.js's clip, or null while the
 *   Clips page doesn't list the highlight; openInClips(streak); openMenu(row, opts), a
 *   line's right-click menu (highlight_menu.js); and onChange() once one was changed here,
 *   before the rest of the app hears of it.
 * @returns {{ list: (rows) => HTMLElement }}  the list of detail_pane.js's `rows`. The same
 *   rows as the last time give the same list, brought up to date where it stands: takes,
 *   renders and answers from the game come while a note is typed. A line that was opened is
 *   drawn open the next time too.
 */
export function createHighlightLines({ clipOf, openInClips, openMenu, onChange }) {
  const opened = new WeakSet();
  // The last list and what it was made of.
  let last = { rows: [], lines: [], node: null };

  /** What is under an open line. `setTick(on)` ticks it for the next capture, `typed()`
   *  comes after a change in one of its boxes. */
  function buildOpen(row, { setTick, typed }) {
    const { part, streak, same } = row;
    const node = el('div', 'highlights-open');
    node.setAttribute('role', 'group');
    node.setAttribute('aria-label', S.numbered(row.rowNum));
    const kills = el('ol', 'highlights-kills');
    kills.setAttribute('aria-label', S.KILLS);
    const range = buildRange(streak, typed);
    const fields = el('div', 'highlights-fields');
    const note = buildNote(streak, typed);
    fields.append(range.node, note.node);
    const slot = el('div', 'same-highlight-slot');
    const clip = buildClipLine(row, {
      clipOf: () => clipOf(part, streak),
      on: { open: () => openInClips(streak), setTick },
    });
    node.append(kills, fields, slot, clip.node);
    node.addEventListener('keyup', ({ key, target }) => {
      if (key === 'Tab' && target.matches('input, textarea')) bringIntoSight(target);
    });
    let noted = { words: '', other: null };
    return {
      node,
      refresh() {
        drawKills(kills, streak, part.tickrate);
        range.refresh();
        note.refresh();
        clip.refresh();
        // Only where the two copies differ is there something to do here.
        const conflict = same.conflictOf(streak);
        const words = conflict ? sameHighlightNote(streak, same, row.isShown) : '';
        // The same words can be of another copy: a rescan of its demo makes a new one.
        if (words === noted.words && conflict?.other === noted.other) return;
        noted = { words, other: conflict?.other };
        if (slot.contains(document.activeElement)) node.querySelector('.streak-notes-input').focus({ preventScroll: true });
        slot.innerHTML = words;
        wireUseOnBoth(slot, { streak, demo: part, conflict, stillInQueue: (s) => same.holds(s), onChanged: row.redraw });
      },
    };
  }

  /** The line's words: when, how long, whose, which part, the weapons, then what is
   *  true of only some: its tags, its cut, the note and the same highlight elsewhere. */
  function buildWords(row) {
    const { part, streak, showPlayer, same } = row;
    const node = el('div', 'highlights-words');
    const what = el('div', 'highlights-what');
    const time = el('b', 'highlights-time');
    const length = el('span', 'highlights-length');
    const weapons = el('span', 'highlights-weapons');
    what.append(time, length);
    if (showPlayer) {
      const player = el('span', 'highlights-player', streak.target_player || '');
      player.title = H.PLAYER_TITLE;
      what.append(player);
    }
    what.append(weapons);
    if (row.partChip) weapons.insertAdjacentHTML('beforebegin', row.partChip);
    const tags = el('div');
    const cut = el('div', 'highlights-cut');
    const note = el('div', 'highlights-note');
    const sameLine = el('div', 'highlights-same');
    node.append(what, cut, tags, note, sameLine);
    return {
      node,
      note,
      refresh() {
        write(time, clockFloor(highlightStartSeconds(streak, part.tickrate)));
        write(length, durationText(highlightDurationSeconds(streak, part.tickrate)));
        write(weapons, weaponsText(streak));
        weapons.title = streak.timeline_string || '';
        say(cut, cutText(streak));
        tags.innerHTML = highlightTagsHtml(streak);
        // Under an open line both are in its boxes.
        say(note, opened.has(streak) ? '' : String(streak.notes || '').trim());
        sameLine.innerHTML = opened.has(streak) && same.conflictOf(streak) ? '' : sameHighlightNote(streak, same, row.isShown);
        sameLine.querySelector('.same-highlight-use-btn')?.remove();
      },
    };
  }

  /** The highlight's word for being on the Clips page, which opens its clip there, and
   *  that its Kill Range isn't its take's any more. */
  function buildState({ part, streak }) {
    const node = el('div', 'highlights-state');
    const word = button('highlights-state-word', '', { title: S.OPEN_IN_CLIPS_TITLE, onClick: () => openInClips(streak) });
    const changed = el('span', 'highlights-changed-since');
    node.append(word, changed);
    return {
      node,
      refresh() {
        const said = clipWord(streak, clipOf(part, streak));
        const since = said?.status ? changedSinceCapture(streak) : null;
        say(changed, since?.label ?? '');
        changed.title = since?.title ?? '';
        say(word, said?.word ?? '');
        word.classList.toggle('highlights-has-take', !!said?.status);
        word.style.setProperty('--clip-status', said?.status ? statusColor(said.status) : '');
      },
    };
  }

  function line(row) {
    const { part, streak, rowNum } = row;
    const item = el('div', 'highlights-item');
    item.setAttribute('role', 'listitem');
    const top = el('div', 'highlights-line');
    const kills = el('div', 'highlights-badge');
    const words = buildWords(row);
    const state = buildState(row);
    const watch = button('streak-try-btn highlights-watch', S.WATCH);
    watch.dataset.try = 'watch';
    watch.setAttribute('aria-label', S.watch(rowNum));
    const marks = createMarkWords({
      label: S.marks(rowNum),
      markOf: () => streak.curation || '',
      onPick(mark) {
        setCuration(streak, mark);
        edited();
      },
    });
    const arrow = button('highlights-arrow', undefined, { onClick: () => setOpen(!opened.has(streak)) });
    arrow.setAttribute('aria-label', S.more(rowNum));
    arrow.append(icon(DOWN_ICON));
    const number = el('span', 'highlights-number', String(rowNum));
    top.append(number, kills, words.node, state.node, watch, marks.node, arrow);
    item.append(top);
    wireTryButtons(item, part, streak);
    let open = null;

    function refresh() {
      const count = Number(streak.kill_count) || 0;
      kills.replaceChildren(String(count), el('small', '', H.KILLS_UNIT));
      kills.title = H.killsTitle(count);
      watch.disabled = isTryBusy();
      item.classList.toggle('highlights-is-dim', !!rowDim(isSkipped(streak), row.same.repeatOf(streak)));
      [words, state, marks, open].forEach((piece) => piece?.refresh());
    }

    /** After a change made on the line or under it. */
    function edited() {
      onChange();
      refresh();
      row.onEdit();
    }
    /** After one in a box: once the press that left the box is over, as what it presses
     *  may move, or go, with the change. */
    const typed = () => afterMove(edited);

    function setTick(on) {
      streak.selected = on;
      logFrontendEvent(S.tickLog(on));
      edited();
    }

    function setOpen(on) {
      if (on) opened.add(streak);
      else opened.delete(streak);
      item.classList.toggle('highlights-is-open', on);
      arrow.setAttribute('aria-expanded', String(on));
      arrow.title = on ? S.LESS_TITLE : S.MORE_TITLE;
      open?.node.remove();
      open = on ? buildOpen(row, { setTick, typed }) : null;
      if (open) item.append(open.node);
      refresh();
    }

    /** Puts the cursor in the box that `selector` finds under an open line. */
    function toBox(selector) {
      const box = open?.node.querySelector(selector);
      if (!box) return null;
      box.focus({ preventScroll: true });
      bringIntoSight(box);
      return box;
    }
    /** The same, opening the line first. */
    function openAt(selector) {
      if (!opened.has(streak)) setOpen(true);
      return toBox(selector);
    }
    const openNote = () => { openAt('.streak-notes-input'); };
    // Selected, so that a number typed takes the place of the one there.
    const openRange = () => openAt('.kr-start-input').select();

    onMenuAsked(item, (where) => openMenu(row, {
      ...where, node: item, clip: clipOf(part, streak), on: { openInClips: () => openInClips(streak), setTick, openNote, openRange },
    }));
    // The words open it too, unless that press selected some of them to copy.
    [number, kills, words.node].forEach((node) => {
      // What an earlier press selected stays so after one on what can't be selected.
      node.addEventListener('pointerdown', (e) => {
        if (e.button === 0 && !e.target.closest('.highlights-what')) window.getSelection().removeAllRanges();
      });
      node.addEventListener('click', (e) => {
        if (String(window.getSelection())) return;
        const note = words.note.contains(e.target);
        setOpen(!opened.has(streak));
        if (note) toBox('.streak-notes-input');
      });
    });
    setOpen(opened.has(streak));
    return { item, refresh };
  }

  function list(rows) {
    if (last.node && rows.length === last.rows.length && rows.every((row, i) => ROW_KEYS.every((key) => row[key] === last.rows[i][key]))) {
      last.lines.forEach(({ refresh }) => refresh());
      return last.node;
    }
    const node = el('div');
    node.id = 'detail-streaks-list';
    node.setAttribute('role', 'list');
    const lines = rows.map(line);
    node.append(...lines.map(({ item }) => item));
    last = { rows, lines, node };
    return node;
  }

  return { list };
}
