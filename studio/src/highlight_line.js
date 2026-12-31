// highlight_line.js
// A highlight on the new look's Demos page, in place of Highlight Details' card: one line
// with what it is, Watch, and Keep, Maybe or Skip. Its arrow opens the rest under it:
// every kill, which of them to clip, the note, and the way to its clip. What happens to a
// clip after that (its name, its status, its takes, its capture) is on the Clips page.

import { changedSinceCapture } from './captured_range.js';
import { button, DOWN_ICON, el, icon, onRowPress } from './shell_nodes.js';
import { clipWord, cutText, tickOffer, weaponsText } from './highlight_line_logic.js';
import { bringIntoSight, buildNote, buildRange, buildSameLine, drawKills, keepInSight } from './highlight_open_parts.js';
import { highlightTagsHtml } from './highlight_tags.js';
import { highlightDurationSeconds, highlightStartSeconds } from './highlight_time.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { createMarkWords } from './mark_words.js';
import { afterMove } from './press_wait.js';
import { sameHighlightNote } from './same_highlight_notes.js';
import { handTickTitle, rowDim } from './same_highlight_rows.js';
import { statusColor } from './status_colors.js';
import { isSkipped, setCuration } from './take_index.js';
import { clockFloor, durationText } from './time_format.js';
import { wireTryButtons } from './watch_in_game_cell.js';
import { isTryBusy } from './watch_in_game_logic.js';
import { STRINGS } from './strings.js';

const S = STRINGS.HIGHLIGHTS_SIDE;
const H = STRINGS.HIGHLIGHTS;
// What a line is made of once: with any other of them it is another line.
const ROW_KEYS = ['streak', 'part', 'rowNum', 'showPlayer', 'partChip'];

/** Shows `text` in `node`, which is gone while there is none. */
function say(node, text) {
  node.textContent = text;
  node.hidden = !text;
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
 *   Clips page doesn't list the highlight; openInClips(streak); onOpen() when a line is
 *   opened; and onChange() once one was changed here, before the rest of the app hears of it.
 * @returns {{ list: (rows) => HTMLElement }}  the list of detail_pane.js's `rows`. The same
 *   rows as the last time give the same list, brought up to date where it stands: takes,
 *   renders and answers from the game come while a note is typed. A line that was opened is
 *   drawn open the next time too.
 */
export function createHighlightLines({ clipOf, openInClips, onOpen = () => {}, onChange }) {
  const opened = new WeakSet();
  // The last list and what it was made of.
  let last = { rows: [], lines: [], node: null };

  /** What is under an open line. `edited()` after a press in it, `typed()` after a change
   *  in one of its boxes. */
  function buildOpen(row, { edited, typed }) {
    const { part, streak, same } = row;
    const node = el('div', 'highlights-open');
    node.setAttribute('role', 'group');
    node.setAttribute('aria-label', S.numbered(row.rowNum));
    const kills = el('ol', 'highlights-kills');
    kills.setAttribute('aria-label', S.KILLS);
    const range = buildRange(streak, typed, () => note.box);
    const fields = el('div', 'highlights-fields');
    const note = buildNote(streak, typed);
    fields.append(range.node, note.node);
    const sameLine = buildSameLine({ demo: part, streak, same, onChanged: row.redraw, focusAfter: () => note.box });
    const clip = buildClipLine(row, {
      clipOf: () => clipOf(part, streak),
      on: {
        open: () => openInClips(streak),
        setTick(on) {
          streak.selected = on;
          logFrontendEvent(S.tickLog(on));
          edited();
        },
      },
    });
    node.append(kills, fields, sameLine.node, clip.node);
    keepInSight(node);
    return {
      node,
      refresh() {
        drawKills(kills, streak, part.tickrate);
        range.refresh();
        note.refresh();
        clip.refresh();
        // Only where the two copies differ is there something to do here.
        sameLine.refresh((conflict) => (conflict ? sameHighlightNote(streak, same, row.isShown) : ''));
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
        time.textContent = clockFloor(highlightStartSeconds(streak, part.tickrate));
        length.textContent = durationText(highlightDurationSeconds(streak, part.tickrate));
        weapons.textContent = weaponsText(streak);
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
    const arrow = button('highlights-arrow', undefined, { onClick: press });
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

    function setOpen(on) {
      if (on) opened.add(streak);
      else opened.delete(streak);
      item.classList.toggle('highlights-is-open', on);
      arrow.setAttribute('aria-expanded', String(on));
      arrow.title = on ? S.LESS_TITLE : S.MORE_TITLE;
      open?.node.remove();
      open = on ? buildOpen(row, { edited, typed }) : null;
      if (open) item.append(open.node);
      refresh();
    }

    function press() {
      setOpen(!opened.has(streak));
      if (opened.has(streak)) onOpen();
    }

    onRowPress(top, (e) => {
      const note = words.note.contains(e.target);
      press();
      const box = note && open?.node.querySelector('.streak-notes-input');
      if (!box) return;
      box.focus({ preventScroll: true });
      bringIntoSight(box);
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
