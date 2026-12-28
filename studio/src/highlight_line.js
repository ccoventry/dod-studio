// highlight_line.js
// A highlight on the new look's Demos page, in place of Highlight Details' card: one line
// with what it is, Watch, and Keep, Maybe or Skip. Its arrow opens the rest under it:
// every kill, which of them to clip, the note, and the way to its clip. What happens to a
// clip after that (its name, its status, its takes, its capture) is on the Clips page.

import { button, el, icon } from './shell_nodes.js';
import { wireKillRange, wireNote } from './highlight_fields.js';
import { clipWord, cutText, isThereByTick, killRows, weaponsText } from './highlight_line_logic.js';
import { highlightTagsHtml } from './highlight_tags.js';
import { highlightDurationSeconds, highlightStartSeconds } from './highlight_time.js';
import { logFrontendEvent } from './ipc_bridge.js';
import { createMarkWords } from './mark_words.js';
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

/** Shows `text` in `node`, which is gone while there is none. */
function say(node, text) {
  node.textContent = text;
  node.hidden = !text;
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
    if (!kept) kill.title = S.KILL_OUT_TITLE;
    kill.append(el('span', '', time), weapon);
    return kill;
  }));
}

/** Which kills to clip: Highlight Details' two boxes and its reset, `refresh()` once they
 *  or the range changed. */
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
  wireKillRange(node, streak, onChange);
  return {
    node,
    refresh() {
      from.value = streak.start_index + 1;
      to.value = streak.end_index + 1;
      const cut = isRangeModified(streak);
      if (!cut && document.activeElement === reset) from.focus({ preventScroll: true });
      reset.hidden = !cut;
    },
  };
}

/** The note's box, and `onTyped()` shortly after typing stops. */
function buildNote(streak, onTyped) {
  const node = el('label', 'highlights-field highlights-note-field');
  const box = el('textarea', 'streak-notes-input');
  box.rows = 1;
  box.placeholder = H.NOTES_PLACEHOLDER;
  box.value = streak.notes || '';
  node.append(el('span', 'highlights-label', S.NOTE), box);
  wireNote(node, streak, onTyped);
  return node;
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
      const byTick = isThereByTick(streak, clip);
      const skipped = !clip && isSkipped(streak);
      say(words, clip ? (byTick ? S.THERE_BY_TICK : S.ITS_CLIP) : (skipped ? H.SKIPPED_CB_TITLE : ''));
      open.hidden = !clip;
      untick.hidden = !byTick;
      tick.hidden = !!clip || skipped;
      tick.title = handTickTitle(same, streak) || S.TICK_FOR_CAPTURE_TITLE;
      // The button pressed gave way to the others.
      if (had && document.activeElement === document.body) [...node.querySelectorAll('button')].find((b) => !b.hidden)?.focus({ preventScroll: true });
    },
  };
}

/**
 * @param {object} app  clipOf(demo, streak) clips_page_logic.js's clip, or null while the
 *   Clips page doesn't list the highlight; openInClips(streak); and onChange() once one
 *   was changed here, before the rest of the app hears of it.
 * @returns {{ line: (row) => HTMLElement }}  the line of detail_pane.js's `row`. One that
 *   was opened is drawn open the next time too.
 */
export function createHighlightLines({ clipOf, openInClips, onChange }) {
  const opened = new WeakSet();

  /** What is under an open line. `edited()` after each change made in it. */
  function buildOpen(row, edited) {
    const { part, streak, same } = row;
    const node = el('div', 'highlights-open');
    const kills = el('ol', 'highlights-kills');
    kills.setAttribute('aria-label', S.KILLS);
    const range = buildRange(streak, edited);
    const fields = el('div', 'highlights-fields');
    fields.append(range.node, buildNote(streak, edited));
    const slot = el('div', 'same-highlight-slot');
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
    node.append(kills, fields, slot, clip.node);
    let noted = '';
    return {
      node,
      refresh() {
        drawKills(kills, streak, part.tickrate);
        range.refresh();
        clip.refresh();
        // Only where the two copies differ is there something to do here.
        const conflict = same.conflictOf(streak);
        const note = conflict ? sameHighlightNote(streak, same, row.isShown) : '';
        if (note === noted) return;
        noted = note;
        if (slot.contains(document.activeElement)) node.querySelector('.streak-notes-input').focus({ preventScroll: true });
        slot.innerHTML = note;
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

  /** The highlight's word for being on the Clips page, which opens its clip there. */
  function buildState({ part, streak }) {
    const node = el('div', 'highlights-state');
    return {
      node,
      refresh() {
        const said = clipWord(streak, clipOf(part, streak));
        node.replaceChildren();
        if (!said) return;
        const word = button('highlights-state-word', said.word, { title: S.OPEN_IN_CLIPS_TITLE, onClick: () => openInClips(streak) });
        if (said.status) word.style.setProperty('--clip-status', statusColor(said.status));
        node.append(word);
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
    watch.disabled = isTryBusy();
    watch.setAttribute('aria-label', S.watch(rowNum));
    const marks = createMarkWords({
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
      item.style.setProperty('--card-dim', rowDim(isSkipped(streak), row.same.repeatOf(streak)) || '1');
      [words, state, marks, open].forEach((piece) => piece?.refresh());
    }

    /** After a change made on the line or under it: drawn where it stands, so nothing
     *  that has the focus or is being typed in goes. */
    function edited() {
      onChange();
      refresh();
      row.onEdit();
    }

    function setOpen(on) {
      if (on) opened.add(streak);
      else opened.delete(streak);
      item.classList.toggle('highlights-is-open', on);
      arrow.setAttribute('aria-expanded', String(on));
      arrow.title = on ? S.LESS_TITLE : S.MORE_TITLE;
      open?.node.remove();
      open = on ? buildOpen(row, edited) : null;
      if (open) item.append(open.node);
      refresh();
    }

    // The words open it too, unless that press selected some of them to copy.
    [number, kills, words.node].forEach((node) => node.addEventListener('click', (e) => {
      if (String(window.getSelection())) return;
      const note = words.note.contains(e.target);
      setOpen(!opened.has(streak));
      if (note) open?.node.querySelector('.streak-notes-input').focus();
    }));
    setOpen(opened.has(streak));
    return item;
  }

  return { line };
}
