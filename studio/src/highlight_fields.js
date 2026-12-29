// highlight_fields.js
// What you type or pick on a highlight, wired: its Kill Range, status, clip name and
// note. The boxes are highlight_card.js's (`fieldsHtml`, `stateHtml`); a card in
// Highlight Details (detail_pane.js), and in the new look an open line on Demos
// (highlight_line.js) and an open clip on Clips (clip_details.js), work the same way
// because all of them wire them here.

import { STRINGS } from './strings.js';
import { showToast } from './toast.js';
import { setStatusByHand, restoreStatus } from './take_index.js';
import { automaticClipName } from './clip_name.js';
import { getClipNameTemplate, refreshClipNamePreview } from './clip_name_ui.js';
import { refreshAfterTyping } from './input_refresh.js';
import { updateStreakVisuals } from './streak_visuals.js';

const lastKillOf = (streak) => Math.max((streak.kills || []).length - 1, 0);

/** Fills in the whole Kill Range where a highlight has none yet, as the boxes need it. */
export function fillKillRange(streak) {
  if (streak.start_index === undefined) streak.start_index = 0;
  if (streak.end_index === undefined) streak.end_index = lastKillOf(streak);
}

/** The two Kill Range boxes and their reset. `onChange()` hears of each change made. */
export function wireKillRange(card, streak, onChange) {
  const last = lastKillOf(streak);
  const setRange = (start, end) => {
    streak.start_index = start;
    streak.end_index = end;
    updateStreakVisuals(streak);
    onChange();
  };
  const startInput = card.querySelector('.kr-start-input');
  const endInput = card.querySelector('.kr-end-input');
  startInput.addEventListener('change', () => {
    const v = Math.min(Math.max(parseInt(startInput.value, 10) - 1, 0), streak.end_index);
    setRange(Number.isNaN(v) ? 0 : v, streak.end_index);
  });
  endInput.addEventListener('change', () => {
    const v = Math.max(Math.min(parseInt(endInput.value, 10) - 1, last), streak.start_index);
    setRange(streak.start_index, Number.isNaN(v) ? last : v);
  });
  card.querySelector('.kr-reset-btn')?.addEventListener('click', () => setRange(0, last));
}

/** The status box: free in both directions (#105, D9); the mark and the Undo toast are
 *  what keep a hand-set status honest. `onChange()` hears of the pick and of its Undo. */
export function wireStatus(card, streak, onChange) {
  card.querySelector('.streak-status-select').addEventListener('change', (e) => {
    const previous = setStatusByHand(streak, e.target.value);
    onChange();
    showToast(STRINGS.HIGHLIGHTS.statusSetToast(e.target.value), 'info', 6000, {
      action: {
        label: STRINGS.HIGHLIGHTS.UNDO,
        onClick: () => {
          restoreStatus(streak, previous);
          onChange();
        },
      },
    });
  });
}

/** Shows the clip's name in its box: the typed one, else the automatic one greyed. */
export function drawClipName(input, { demo, streak, projectTeams }) {
  const typed = streak.clipName || '';
  if (input.value !== typed) input.value = typed;
  input.placeholder = automaticClipName(demo, streak, getClipNameTemplate(), { projectTeams }).name;
}

/** The clip name box (#441): the automatic name shows greyed until a typed one replaces
 *  it. `onChange()` hears of a name once it is entered. */
export function wireClipName(card, { demo, streak, projectTeams, onChange }) {
  const input = card.querySelector('.streak-clip-name-input');
  drawClipName(input, { demo, streak, projectTeams });
  input.addEventListener('input', (e) => {
    streak.clipName = e.target.value;
  });
  input.addEventListener('change', (e) => {
    const typed = e.target.value.trim();
    if (typed) streak.clipName = typed;
    else delete streak.clipName;
    e.target.value = typed;
    refreshClipNamePreview();
    onChange();
  });
}

/** The note. `onTyped()` runs shortly after typing stops, not per keystroke, and not only
 *  on 'change', which an undo (Ctrl+Z) never fires until blur (#535). */
export function wireNote(card, streak, onTyped) {
  const input = card.querySelector('.streak-notes-input');
  input.addEventListener('input', (e) => {
    streak.notes = e.target.value;
  });
  refreshAfterTyping(input, onTyped);
}
