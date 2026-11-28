// p47_convert_logic.js
// The rules behind the Damaged Demos tab's protocol-47 section (#1553), with
// no DOM: what each listed demo's row says, which rows start ticked, what a
// pick sends, and the lines a Convert or Undo run shows. The backend is
// native::patch::protocol47_files through protocol47_convert_manager.rs:
// `find_protocol47_demos_cmd` lists `{ old: [OldDemo], converted:
// [ConvertedDemo] }`, and Convert and Undo resolve an Outcome
// `{ done: [{ path, kept, twin }], skipped: [{ path, reason }], record, leftovers }`.

import { STRINGS } from './strings.js';
import { fileNameOf } from './path_display.js';

/** Whether two spellings of a Windows path name one file. */
export function samePath(a, b) {
  const key = (p) => String(p || '').replace(/\//g, '\\').toLowerCase();
  return key(a) === key(b);
}

/**
 * What a listed demo's "Already converted" cell says, `{ text, title }`, or
 * null when nothing is known: a converted copy beside it (Convert adopts it),
 * one in another folder (left there), or a `_p48` name beside it that holds
 * another recording.
 */
export function rowNote(demo) {
  const P = STRINGS.P47;
  const twin = demo?.twin;
  if (twin?.beside) return { text: P.twinBeside(fileNameOf(twin.path)), title: P.twinBesideTitle(twin.path) };
  if (twin) return { text: P.twinElsewhere(twin.path), title: P.TWIN_ELSEWHERE_TITLE };
  if (demo?.unrelated_p48) return { text: P.unrelatedP48(fileNameOf(demo.unrelated_p48)), title: '' };
  return null;
}

/** Whether a listed demo starts ticked: not when a converted copy of it sits
 *  in another folder, so converting it again is a choice. */
export function tickedByDefault(demo) {
  return !demo?.twin || demo.twin.beside === true;
}

/** What Convert sends for a ticked demo: its path, and its twin only when the
 *  twin is beside it (the backend checks the bytes again before adopting). */
export function pickOf(demo) {
  return { path: demo.path, twin: demo?.twin?.beside ? demo.twin.path : null };
}

/** The row text a Convert run gives the demo at `path`, or null when the run
 *  never reached it. */
export function convertResultText(path, outcome) {
  const P = STRINGS.P47;
  const done = (outcome?.done || []).find((d) => samePath(d.path, path));
  if (done) return done.twin ? P.adopted(fileNameOf(done.twin)) : P.CONVERTED;
  const skipped = (outcome?.skipped || []).find((s) => samePath(s.path, path));
  return skipped ? P.skipped(skipped.reason) : null;
}

/** The row text an Undo run gives the converted demo at `path`, or null. */
export function undoResultText(path, outcome) {
  const P = STRINGS.P47;
  if ((outcome?.done || []).some((d) => samePath(d.path, path))) return P.PUT_BACK;
  const skipped = (outcome?.skipped || []).find((s) => samePath(s.path, path));
  return skipped ? P.notPutBack(skipped.reason) : null;
}

/** `{ pct, text }` for a `p47_convert_progress` event (`kind` 'convert' or
 *  'undo'); before the first one, 0% and "Starting…". */
export function progressView(kind, p) {
  const P = STRINGS.P47;
  if (!p || !p.total) return { pct: 0, text: P.STARTING };
  const pct = Math.max(0, Math.min(100, Math.round((p.done / p.total) * 100)));
  const line = kind === 'undo' ? P.puttingBack : P.converting;
  return { pct, text: line(p.done, p.total, p.demo || '') };
}

/** The status line a run ends on. */
export function summaryLine(kind, outcome, secs) {
  const P = STRINGS.P47;
  const done = (outcome?.done || []).length;
  const skipped = (outcome?.skipped || []).length;
  return kind === 'undo' ? P.undoneLine(done, skipped, secs) : P.convertedLine(done, skipped, secs);
}
