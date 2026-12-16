// skipped_demos_line.js
// A demo the game's batch skipped (#2025): the hook DLL gives up on a demo
// that didn't load in three minutes, stopped, ended early, or couldn't be
// put in a `viewdemo` line, and says why. A line under the capture status
// line names each skipped demo and the reason, and a toast says it once, so
// the user learns why that demo's clips are missing without reading the
// game's console. The lines stay after the batch ends, for someone back from
// an overnight batch, and go at the next batch's start.
//
// Fed by `capture_demo_skipped` (capture_manager.rs: `{ demo, number, why }`, `demo`
// and `number` null when the hook's line names none) and `capture_status`, for when a
// batch starts. The activity log's line is written by the backend
// (native capture_engine/markers.rs). Last Batch shows the reason on each of
// the demo's clips (batch_results.js).

import { STRINGS } from './strings.js';

let started = false;

/** The line for one report, or '' when it says nothing. */
export function skippedLine(payload) {
  const why = typeof payload?.why === 'string' ? payload.why.trim() : '';
  if (!why) return '';
  const demo = typeof payload?.demo === 'string' ? payload.demo.trim() : '';
  return STRINGS.SKIPPED_DEMOS.line(demo, why);
}

/** Listens for the reports and keeps `el` (the lines) up to date. */
export function startSkippedDemosLine({ el, listen, toast = () => {} }) {
  // The capture pane's setup can run again; one set of listeners is enough.
  if (started) return;
  started = true;
  let batchRunning = false;
  let lines = [];
  let numbers = new Set();

  const show = () => {
    if (!el) return;
    el.hidden = lines.length === 0;
    el.textContent = lines.join('\n');
    el.title = lines.length ? STRINGS.SKIPPED_DEMOS.LINE_TITLE : '';
  };

  listen('capture_status', (event) => {
    const running = !!event.payload?.running;
    if (running && !batchRunning) {
      lines = [];
      numbers = new Set();
      show();
    }
    batchRunning = running;
  }).catch((err) => console.error('Failed to register the skipped demos status listener:', err));

  listen('capture_demo_skipped', (event) => {
    const line = skippedLine(event.payload);
    if (!line) return;
    // The hook skips a demo once: the number tells two same-named files
    // apart. A report without one (the batch file unreadable) shows once.
    const number = Number.isInteger(event.payload?.number) ? event.payload.number : null;
    if (number === null ? lines.includes(line) : numbers.has(number)) return;
    if (number !== null) numbers.add(number);
    lines.push(line);
    // One toast says what happened; a long batch's many skips are a second,
    // short one, and the lines carry the rest.
    if (lines.length === 1) toast(line);
    else if (lines.length === 2) toast(STRINGS.SKIPPED_DEMOS.MORE);
    show();
  }).catch((err) => console.error('Failed to register the skipped demos listener:', err));
}
