// project_open_progress.js
// What the queue's line says while a project opens (#958): "Opening the
// project…" while its file is read and applied, then "Looking for 3 missing
// demos…" while project_demos.js searches the folders for the demos that
// moved (the search itself says how many, through the function searching()
// returns: another search can be under way). Both slide,
// since neither can be measured. The line is handed to the grouping the
// loaded demos start in between (queue_match_groups.js), and the search
// gives it back to the grouping when it ends (queue_progress.js).

import { queueProgress } from './queue_progress.js';
import { STRINGS } from './strings.js';

/**
 * @param {object} [deps]  `progress` the queue's line (queue_progress.js),
 *   for tests.
 */
export function createProjectOpenProgress({ progress = queueProgress() } = {}) {
  let opening = null;
  let searching = null;

  return {
    /** The file is being read. */
    opening() {
      opening = progress.begin({ text: STRINGS.MAIN.OPENING_PROJECT });
    },
    /** The file is applied: the line says `text` (or the line from before),
     *  and the grouping the demos start puts it back when it ends. */
    opened(text = null) {
      progress.end(opening, text);
      opening = null;
    },
    /** The check for demos that moved starts. Returns what to call with how
     *  many are missing once it looks for them (locateMissingDemos'
     *  `onSearch`). */
    searching() {
      const job = progress.begin({ text: STRINGS.MAIN.CHECKING_PROJECT_DEMOS });
      searching = job;
      return (missing) => progress.show(job, { text: STRINGS.MAIN.lookingForMissingDemos(missing), indeterminate: true });
    },
    /** The search is over (before any dialog about what it found). */
    searched() {
      progress.end(searching);
      searching = null;
    },
  };
}
