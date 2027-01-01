// gone_takes.js
//
// Keeps the project's record of its takes (take_record.js) up to date with what
// Studio deletes: a take that went is marked, so the Clips page renders, opens and
// deletes the clip's newest take that is there. One put back from the Recycle Bin
// counts again once the render list has it, as a scan of it does. A take deleted by
// hand outside Studio, or while its project wasn't open, is not heard of.

import { listen } from '@tauri-apps/api/event';
import { logFrontendEvent } from './ipc_bridge.js';
import { takesNotedLine } from './project_log.js';
import { isTakeGone, setTakeGone } from './take_record.js';

/**
 * @param {object} app  `getTakeIndex()` the open project's take index,
 *   `markDirty()` to mark the project unsaved. `io` swaps the event listener
 *   and the activity log out in tests.
 */
export function createGoneTakes({ getTakeIndex, markDirty, io = { listen, log: logFrontendEvent } }) {
  // The takes in the render list, as last heard.
  let listed = new Set();

  /** Marks the takes `keys` in the project as gone or there. */
  function mark(keys, gone) {
    const changed = [...keys].filter((key) => setTakeGone(getTakeIndex(), key, gone));
    if (changed.length === 0) return;
    io.log(takesNotedLine(changed.length, gone));
    markDirty();
  }

  /** `takes_deleted`: a take's rows leave the list before its folder goes, so one still
   *  listed is a copy of it on another drive. A block folder is named only once no
   *  take is left in it. */
  function noteDeleted(takes) {
    mark((takes || []).filter((take) => take.block_folder && !listed.has(take.take_key)).map((take) => take.take_key), true);
  }

  function noteListed(jobs) {
    listed = new Set((jobs || []).map((job) => job.take_key));
    mark([...listed].filter((key) => isTakeGone(getTakeIndex(), key)), false);
  }

  function hear(name, work) {
    Promise.resolve(io.listen(name, (event) => work(event.payload)))
      .catch((err) => console.error(`Failed to register ${name} listener (gone takes):`, err));
  }

  return {
    /** Starts following what Studio deletes and lists. */
    start() {
      hear('takes_deleted', noteDeleted);
      hear('render_jobs_snapshot', noteListed);
    },
  };
}
