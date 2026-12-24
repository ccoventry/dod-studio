// p47_convert_logic.js
// The rules behind the Damaged Demos tab's protocol-47 section (#1553), with
// no DOM: what each listed demo's row says, which rows start ticked, what a
// pick sends, and the lines a Find, Convert or Undo run shows. The backend is
// native::patch::protocol47_files through protocol47_convert_manager.rs:
// `find_protocol47_demos_cmd` lists `{ old: [OldDemo], converted:
// [ConvertedDemo] }`, and Convert and Undo resolve an Outcome
// `{ done: [{ path, kept, twin }], skipped: [{ path, reason }], record,
// leftovers, cancelled, stopped }`. Progress events carry `{ step, done,
// total, demo }`, `step` one of reading, twins, converting, putting_back,
// keys.

import { STRINGS } from './strings.js';
import { fileNameOf, samePath, shownPath } from './path_display.js';

/**
 * What a listed demo's "Already converted" cell says, `{ text, title }`, or
 * null when nothing is known: a converted copy beside it (Convert adopts it),
 * one in another folder (left there), or a `_p48` name beside it that holds
 * another recording.
 */
export function rowNote(demo) {
  const P = STRINGS.P47;
  const twin = demo?.twin;
  if (twin?.beside) return { text: P.twinBeside(fileNameOf(twin.path)), title: P.twinBesideTitle(shownPath(twin.path)) };
  if (twin) return { text: P.twinElsewhere(shownPath(twin.path)), title: P.TWIN_ELSEWHERE_TITLE };
  if (demo?.unrelated_p48) return { text: P.unrelatedP48(fileNameOf(demo.unrelated_p48)), title: '' };
  return null;
}

/** What a Converted here row says after its kept original's name,
 *  `{ cls, text, title }`, or null: why Undo can't tell its files now (the
 *  backend's `away`: another drive at the letter, the folder gone), else
 *  that the converted demo is not at its recorded name. */
export function convertedNote(converted) {
  const P = STRINGS.P47;
  if (converted?.away) return { cls: 'p47-away-note', text: P.awayNote(converted.away), title: P.AWAY_TITLE };
  if (converted?.missing) return { cls: 'p47-missing-note', text: P.MISSING_NOTE, title: P.MISSING_TITLE };
  return null;
}

/** What a Converted here row's Undo or Forget sends: its path and the
 *  record entry it was listed from, so two sticks used at one drive letter
 *  with the same demo path are never confused (#1561). */
export function entryRefOf(converted) {
  return { path: converted.path, record: converted.record, index: converted.index };
}

/** The status line after Forget on the Converted here row for `name`: what
 *  the backend forgot (`count`, how many entries it found), not what was
 *  asked. */
export function forgetResultText(name, count) {
  return count ? STRINGS.P47.forgotten(name) : STRINGS.P47.forgetNothing(name);
}

/** The same for a cut-short row that waits to be finished. */
export function waitingForgetResultText(name, count) {
  return count ? STRINGS.P47.waitingForgotten(name) : STRINGS.P47.forgetNothing(name);
}

/** Why a Converted here row's Undo is off, for its tooltip, or null when it
 *  can run: its files are away (the backend's `away`), so it would only be
 *  refused (#1561). */
export function undoOffTitle(converted) {
  return converted?.away ? STRINGS.P47.undoAwayTitle(converted.away) : null;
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

/** The row text a Convert run gives the picked demo at `path`: converted,
 *  skipped and why, or not reached when Cancel or a record that couldn't be
 *  saved stopped the run first; null when the run ended without it (it
 *  failed as a whole). */
export function convertResultText(path, outcome) {
  const P = STRINGS.P47;
  const done = (outcome?.done || []).find((d) => samePath(d.path, path));
  if (done) return done.twin ? P.adopted(fileNameOf(done.twin)) : P.CONVERTED;
  const skipped = (outcome?.skipped || []).find((s) => samePath(s.path, path));
  if (skipped) return P.skipped(skipped.reason);
  return outcome?.cancelled || outcome?.stopped ? P.NOT_REACHED : null;
}

/** The row text an Undo run gives the converted demo at `path`, or null. */
export function undoResultText(path, outcome) {
  const P = STRINGS.P47;
  if ((outcome?.done || []).some((d) => samePath(d.path, path))) return P.PUT_BACK;
  const skipped = (outcome?.skipped || []).find((s) => samePath(s.path, path));
  return skipped ? P.notPutBack(skipped.reason) : null;
}

const percent = (done, total) => (total ? Math.max(0, Math.min(100, Math.round((done / total) * 100))) : 0);

/** `{ pct, text }` for a `p47_convert_progress` event (`kind` 'convert' or
 *  'undo'); before the first one, 0% and "Starting…". */
export function progressView(kind, p) {
  const P = STRINGS.P47;
  if (p?.step === 'keys') return { pct: 100, text: P.KEYS_STEP };
  if (!p || !p.total) return { pct: 0, text: P.STARTING };
  const line = kind === 'undo' ? P.puttingBack : P.converting;
  return { pct: percent(p.done, p.total), text: line(p.done, p.total, p.demo || '') };
}

/** `{ pct, text }` for a `p47_scan_progress` event: reading the demos, then
 *  looking for their converted copies, each with its own bar. */
export function scanProgressView(p) {
  const P = STRINGS.P47;
  const { step, done = 0, total = 0, demo = '' } = p || {};
  const line = step === 'twins' ? P.twinsStep : P.scanning;
  return { pct: percent(done, total), text: line(done, total, demo || '') };
}

/** The status line a run ends on. */
export function summaryLine(kind, outcome, secs) {
  const P = STRINGS.P47;
  const done = (outcome?.done || []).length;
  const skipped = (outcome?.skipped || []).length;
  if (outcome?.stopped) return P.stoppedLine(done, outcome.stopped);
  if (outcome?.cancelled) return kind === 'undo' ? P.cancelledUndoLine(done, secs) : P.cancelledConvertLine(done, secs);
  return kind === 'undo' ? P.undoneLine(done, skipped, secs) : P.convertedLine(done, skipped, secs);
}

/** The toast for a check of converts cut short
 *  (`take_protocol47_recovery_cmd`'s summary): `{ text, type }` when it
 *  finished, put back or left anything, else null (steps that only wait are
 *  listed under the status line, not toasted on every Find). */
export function recoveryToast(summary) {
  const n = (summary?.converted || 0) + (summary?.put_back || 0) + (summary?.changed || 0);
  if (!n) return null;
  return { text: STRINGS.P47.recoveredToast(summary), type: summary.changed ? 'warning' : 'info' };
}

/** `{ title, message }` for Undo Last Convert's confirm, from
 *  `protocol47_undoable_cmd`'s batch: how many demos and which folder. */
export function undoLastConfirm(batch, when) {
  const P = STRINGS.P47;
  const folders = (batch?.folders || []).map(shownPath);
  return {
    title: P.UNDO_LAST_CONFIRM_TITLE(batch?.count || 0),
    message: P.undoLastConfirmMessage(batch?.count || 0, folders, when),
  };
}
