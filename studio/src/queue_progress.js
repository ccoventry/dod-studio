// queue_progress.js
// The Master Demo Queue's progress line and bar (#951): the line beside the
// scan spinner and the bar under it, for everything that reads demos into
// the queue. A scan looks for demos, reads them and groups them by match on
// one bar that never goes back; a split from Start Capture runs each demo's
// split and the scan of its maps on that same bar. They used to overwrite
// each other's line, and the bar stayed empty while folders were listed.
//
// A job owns the line from `begin` to `end`. Work inside a job (a scan's
// grouping, a split's scan) is handed a `place`: the job and the share of
// its bar the work fills, and optionally the line it shows instead of its
// own. The pure parts come first, so they can be tested on their own.

import { STRINGS } from './strings.js';
import { againstLastRun, createClock, hideBar, lastRunKey, showBar } from './progress_view.js';

/// Where a scan's folder count is remembered for "about N last time": the
/// same folders listed without their subfolders (#531) count far fewer, so
/// they get a key of their own. With subfolders it keeps the key older
/// builds saved, which always listed them.
export function scanFoldersKey(paths, includeSubfolders = true) {
  return lastRunKey('queue_scan_last_folders', paths, includeSubfolders ? '' : 'top');
}

/// Each step's share of a scan's bar. Looking for demos is quick unless the
/// folder is a whole drive; checking which demos are new reads 64 KB of each
/// (seconds over hundreds of demos on a cold disk); reading the demos is the
/// scan; grouping reads the analyzer cache the scan just filled.
export const SCAN_STEPS = { looking: [0, 5], keying: [5, 10], reading: [10, 90], grouping: [90, 100] };

/// A split's share of its demo's part of the bar; the scan of the maps it
/// wrote fills the rest.
export const SPLIT_SHARE = 70;

/// `pct` of a step (0-100) as a point on the whole bar, inside `[from, to]`.
export function inRange([from, to], pct) {
  const p = Math.max(0, Math.min(100, Number(pct) || 0));
  return from + ((to - from) * p) / 100;
}

/// `place`'s share `[from, to]`, itself a share of `place`'s range. `text`
/// is the line the inner work shows; without one it keeps `place`'s, if any.
export function nest(place, [from, to], text = place?.text) {
  const range = place?.range ?? [0, 100];
  return { job: place?.job ?? null, range: [inRange(range, from), inRange(range, to)], text };
}

/// A step's own `{ text, pct, indeterminate }` placed on the whole bar.
export function placed(place, view) {
  return {
    ...view,
    pct: inRange(place?.range ?? [0, 100], view.pct),
    text: place?.text ?? view.text,
  };
}

/// One `scan_progress` event as the step's own view, `null` for the last
/// event (complete or cancelled), which says nothing the scan's end doesn't.
/// While folders are listed (`listing`) the bar measures against the last
/// scan of the same folders, `expectedFolders`, or slides; while each listed
/// demo's key is read (`keying`) it counts those, and names one it reads whole
/// (`reading_whole`); then it counts demos read
/// of the total, with the time left `timeLeft` (scan_progress.js).
export function scanStepView(p, { expectedFolders = 0, timeLeft = '' } = {}) {
  if (!p || p.cancelled || p.status === 'Complete') return null;
  if (p.listing) {
    const bar = againstLastRun(p.folders ?? 0, expectedFolders);
    return {
      step: 'looking',
      text: STRINGS.MAIN.lookingLine(p.folders ?? 0, p.demos ?? 0, expectedFolders),
      pct: bar.pct,
      indeterminate: bar.indeterminate,
    };
  }
  if (p.keying) {
    const total = p.total ?? 0;
    const done = Math.min(p.keyed ?? 0, total);
    return {
      step: 'keying',
      text: STRINGS.MAIN.keyingLine(done, total, p.reading_whole),
      pct: total > 0 ? (100 * done) / total : 0,
      indeterminate: false,
    };
  }
  const total = p.total ?? 0;
  const done = Math.min(p.scanned ?? 0, total);
  return {
    step: 'reading',
    text: (p.status || '') + timeLeft,
    pct: total > 0 ? (100 * done) / total : 0,
    indeterminate: false,
  };
}

/// One `match_group_progress` event as the step's own view.
export function groupingStepView(p) {
  const total = p?.total ?? 0;
  const done = Math.min(p?.done ?? 0, total);
  return {
    step: 'grouping',
    text: STRINGS.WORKSPACE.groupingStatus(done, total),
    pct: total > 0 ? (100 * done) / total : 0,
    indeterminate: false,
  };
}

/// The queue's line, by selector. Another place with a line of its own gives
/// its own (copy_progress.js), and a `row` when the whole line is hidden
/// between jobs.
const QUEUE_LINE = { text: '#scan-status', spinner: '#scan-spinner', bar: '#scan-progress' };

/// The line and bar. `begin()` takes them over and starts the job's clock;
/// with `ifIdle`, it gives `null` while another job runs (a regroup started
/// by the queue's Group by never takes the line from a scan). A job that
/// takes the line from another gives it back when it ends (#958: opening a
/// project looks for its missing demos while its grouping runs): the job
/// under it shows where it got to meanwhile, with its own clock. `end` puts
/// up the job's last line when nothing is left running, else the last line
/// of a job that ended meanwhile, under or over it, else the line from
/// before any.
/// `twoLines` makes the text exactly two lines high while the job has the line, so
/// a job naming long and short files in turn doesn't move what is under it.
export function createQueueProgress({ doc = globalThis.document, line = QUEUE_LINE } = {}) {
  const els = () => ({
    row: line.row ? doc?.querySelector(line.row) : null,
    text: doc?.querySelector(line.text),
    spinner: doc?.querySelector(line.spinner),
    bar: doc?.querySelector(line.bar),
  });
  let current = null;
  const draw = () => {
    if (!current) return;
    const { text, bar } = els();
    if (text) text.textContent = current.view.text + current.clock.suffix();
    text?.classList?.toggle('two-lines', current.twoLines);
    showBar(bar, current.view);
  };

  return {
    begin({ ifIdle = false, text = STRINGS.MAIN.SCAN_STARTING, twoLines = false } = {}) {
      if (current && ifIdle) return null;
      const { row, text: textEl, spinner } = els();
      const job = {
        before: current ? current.before : (textEl?.textContent ?? ''),
        under: current,
        twoLines,
        view: { text, pct: 0, indeterminate: true },
        ended: false,
        endText: null,
      };
      job.clock = createClock({ redraw: () => { if (job === current) draw(); } });
      current = job;
      job.clock.start();
      if (row) row.hidden = false;
      if (spinner) spinner.style.display = 'inline-block';
      draw();
      return job;
    },
    show(job, next) {
      if (!job || job.ended) return;
      job.view = { ...job.view, ...next };
      if (job === current) draw();
    },
    /** Milliseconds since `job` began, while it runs. */
    ms(job) {
      return job && !job.ended ? job.clock.ms() : 0;
    },
    end(job, text = null) {
      if (!job || job.ended) return;
      job.ended = true;
      job.endText = text;
      job.clock.stop();
      // A job under another one keeps its last line for when the line is
      // given back.
      if (job !== current) return;
      let next = job.under;
      let lastText = text;
      while (next && next.ended) {
        lastText ??= next.endText;
        next = next.under;
      }
      if (next) {
        // The result is what the line goes back to once the jobs under it
        // end with none of their own: a scan run during a review, or a
        // project opened during a look (#1964).
        for (let under = next; lastText !== null && under; under = under.under) under.before = lastText;
        current = next;
        draw();
        return;
      }
      current = null;
      const { row, text: textEl, spinner, bar } = els();
      if (textEl) textEl.textContent = lastText ?? job.before;
      textEl?.classList?.remove('two-lines');
      if (spinner) spinner.style.display = 'none';
      hideBar(bar);
      if (row) row.hidden = true;
    },
  };
}

// The queue has one line, so the scan, the grouping and the splits share one.
let shared = null;

/** The queue's progress line, made on first use. */
export function queueProgress() {
  if (!shared) shared = createQueueProgress();
  return shared;
}
