// game_problems_line.js
// What went wrong in the batch's game (#1602): a setting that can't work in
// it, a spray that couldn't be read, a demo with too many entities for it.
// The hook DLL shows a problem on the game's screen, but never while a batch
// runs, where it would end up in a clip, so a batch's problems are listed
// under the capture status line instead. The lines stay after the batch ends,
// for someone back from an overnight batch, and go at the next batch's start.
//
// Fed by `capture_game_problem` (capture_manager.rs: the hook's line, each once
// a batch) and `capture_status`, for when a batch starts. The activity log's
// line is written by the backend (native capture_engine/markers.rs).

import { STRINGS } from './strings.js';
import { onBatchStart } from './batch_start.js';

/** How many are listed; past that only their number, and the log has them. */
const LISTED_MAX = 5;

let started = false;

/** The text under the status line for the batch's `problems`, '' for none. */
export function problemLines(problems) {
  const lines = problems.slice(0, LISTED_MAX).map((text) => STRINGS.GAME_PROBLEMS.line(text));
  if (problems.length > LISTED_MAX) lines.push(STRINGS.GAME_PROBLEMS.more(problems.length - LISTED_MAX));
  return lines.join('\n');
}

/** Listens for the problems and keeps `el` (the lines) up to date. */
export function startGameProblemsLine({ el, listen }) {
  // The capture pane's setup can run again; one set of listeners is enough.
  if (started) return;
  started = true;
  let problems = [];

  const show = () => {
    if (!el) return;
    el.hidden = problems.length === 0;
    el.textContent = problemLines(problems);
    el.title = problems.length ? STRINGS.GAME_PROBLEMS.LINE_TITLE : '';
  };

  onBatchStart(listen, () => {
    problems = [];
    show();
  }).catch((err) => console.error('Failed to register the game problems status listener:', err));

  listen('capture_game_problem', (event) => {
    const text = typeof event.payload === 'string' ? event.payload.trim() : '';
    if (!text || problems.includes(text)) return;
    problems.push(text);
    show();
  }).catch((err) => console.error('Failed to register the game problems listener:', err));
}
