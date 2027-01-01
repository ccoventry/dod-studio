// batch_marks.js — tells the backend once what a capture batch marked is in
// the project's file (batch_marks.rs).
//
// A batch's end marks its highlights in the open project, and only a save puts
// them in the file. Until then the batch's record says so, so a Studio that
// crashes, or a PC that restarts overnight, doesn't lose them: the next start
// makes them again. A save that holds the marks settles the batch, and so does
// leaving the project without saving, which is the user's choice.
//
// project_session.js says how the project stands and when it is saved or left;
// capture_pane.js and batch_catch_up.js say when a batch's marks are made.

import { batchMarksSaved } from './ipc_bridge.js';

// How the open project stands: `{ changes, saved }`, its count of changes and
// whether the file has them all.
let projectNow = () => ({ changes: 0, saved: false });
// Batches marked in the open project and not saved yet: { sessionId, changes },
// `changes` the project's count once they were marked.
let unsaved = [];

/** Has `state()` say how the open project stands. Called by the project session. */
export function watchProjectState(state) {
  projectNow = state;
}

/** The marks of these batches are in their project's file, or never will be.
 *  Resolves once the backend has noted it. */
export async function settleBatchMarks(sessionIds) {
  if (sessionIds.length > 0) await batchMarksSaved(sessionIds);
}

/** The batch `sessionId` has just been marked in the open project. */
export function batchMarkedInProject(sessionId) {
  if (!sessionId) return;
  const { changes, saved } = projectNow();
  if (saved) settleBatchMarks([sessionId]);
  else unsaved.push({ sessionId, changes });
}

function settleWhere(isSettled) {
  const settled = unsaved.filter(isSettled);
  unsaved = unsaved.filter((batch) => !isSettled(batch));
  return settleBatchMarks(settled.map((batch) => batch.sessionId));
}

/** The open project was saved, with its first `changes` changes in the file. */
export function projectSavedWith(changes) {
  settleWhere((batch) => batch.changes <= changes);
}

/** The open project goes without a save, by the user's choice: another takes
 *  its place, or Studio ends. Called once nothing can keep it open any more:
 *  a crash after a cancelled close still has its marks made again. Resolves
 *  once that is noted. */
export function projectLeft() {
  return settleWhere(() => true);
}
