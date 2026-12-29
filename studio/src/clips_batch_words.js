// clips_batch_words.js
// What the strip over the new look's clip list says of a batch (clips_batch_strip.js
// draws it), with no DOM: the step a running one is at, and how the last one ended.

import { JOB_STATUS } from './render_jobs.js';
import { STRINGS } from './strings.js';
import { durationTextMs } from './time_format.js';

const S = STRINGS.CLIPS_BATCH;

/** "about 4 min left", or '' with nothing to go by. */
export function leftText(seconds) {
  if (seconds == null || !Number.isFinite(seconds)) return '';
  return seconds < 60 ? S.UNDER_A_MINUTE_LEFT : S.minutesLeft(Math.round(seconds / 60));
}

/** "Took 18 min.", to the minute once there are any. */
const tookText = (ms) => S.took(ms < 90_000 ? durationTextMs(ms) : S.minutes(Math.round(ms / 60_000)));

/** The first name, and how many more. */
const namesText = (names) => (names.length > 1 ? S.andMore(names[0], names.length - 1) : names[0] ?? '');

const listText = (...parts) => parts.filter(Boolean).join(', ');

/** The renders of a running batch, `{ n, total, now, queued }`: the one it is on of how
 *  many, how many run at once, and how many still wait. */
export function renderCounts(rows) {
  const of = (...statuses) => rows.filter(({ status }) => statuses.includes(status)).length;
  const total = rows.length - of(JOB_STATUS.CANCELLED);
  const ended = of(JOB_STATUS.FINISHED, JOB_STATUS.ERROR);
  return { n: Math.min(total, ended + 1), total, now: of(JOB_STATUS.RENDERING), queued: of(JOB_STATUS.QUEUED) };
}

const STAGE_TITLES = { starting: S.STARTING_GAME, loading: S.LOADING_DEMO, checking: S.CHECKING_TAKES };

/**
 * The running capture, `{ title, detail }`. `run` and `position` are clip_batch.js's,
 * null while Start Capture Batch only checks; `held`: it waits between two clips, for room
 * or for an unplugged capture drive (#2014);
 * `rendering`: the rows of a render batch that
 * runs beside it; `nameOf(uid)`: a clip's name, or ''.
 */
export function captureWords({ run, position, held = false, rendering = [], nameOf, now }) {
  if (!run) return { title: S.GETTING_READY, detail: '' };
  if (run.test) return { title: S.TEST, detail: '' };
  const beside = rendering.length ? renderCounts(rendering) : null;
  const also = beside ? S.alsoRendering(beside.n, beside.total) : '';
  if (run.stopsHere && run.stage !== 'checking') return { title: S.STOPPING_HERE, detail: also };
  if (held) return { title: S.waitingToCapture(position.n, position.total), detail: listText(namesText(position.uids.map(nameOf).filter(Boolean)), also) };
  if (run.stage !== 'capturing' || !position.total) return { title: STAGE_TITLES[run.stage] ?? S.GETTING_READY, detail: also };
  // The time left is the whole batch's, which a stop makes shorter.
  const left = run.left && !run.stopping ? Math.max(0, run.left.seconds - (now - run.left.at) / 1000) : null;
  return {
    title: S.capturing(position.n, position.total),
    detail: listText(namesText(position.uids.map(nameOf).filter(Boolean)), leftText(left), also),
  };
}

/** Whether the strip says already what Capture's own status line says of the batch `run`:
 *  the clip it is at. What the batch waits for (room, or a capture drive that was
 *  unplugged, #2014) is only in the line. `held` as in captureWords(). */
export function saysStatusLine(run, held) {
  if (run?.stage !== 'capturing' || run.test) return false;
  // As a wait for room begins, the line is about the clip before it until the drive was
  // looked at.
  return !run.room || run.stopsHere || (held && run.room === 'holding');
}

/** The running renders, the same. `names`: the clips rendering now; `unwatched`: a batch
 *  from before Studio closed may capture beside them. */
export function renderWords({ rows, seconds, names, unwatched = false }) {
  const { n, total } = renderCounts(rows);
  const beside = unwatched ? S.UNWATCHED_BESIDE : '';
  if (!total) return { title: S.LOOKING_FOR_TAKES, detail: beside };
  return { title: S.rendering(n, total), detail: listText(namesText(names), leftText(seconds), beside) };
}

/** A take the last batch left its clip without. */
const isLeftOut = (row) => !row.captured;
/** One that was never tried: nothing went wrong with it. */
export const isNotReached = (row) => row.status === 'not_reached';

/**
 * How the last batches ended, `{ title, detail, note }`, or null with nothing to say.
 * `batch`: batch_results.js's lastBatch(), with its `ms`; `renders`: the last render
 * batch's end (render_batch_progress.js's finish()), its `ms` in it.
 */
export function endWords({ batch, renders }) {
  const rendersTotal = renders ? renders.finished + renders.failed : 0;
  if (!batch && !rendersTotal) return null;
  if (!batch) {
    return {
      title: S.rendered(renders.finished, rendersTotal),
      detail: [renders.failed && S.rendersFailed(renders.failed), tookText(renders.ms)].filter(Boolean).join(' '),
      note: '',
    };
  }
  const outcome = batch.kind && batch.kind !== 'completed' ? batch.outcome : '';
  if (batch.noTakeCheck) return { title: S.NOTHING_CAPTURED, detail: batch.line || outcome, note: '' };
  if (!batch.rows) return { title: S.CHECKING_TAKES, detail: outcome, note: '' };
  const left = batch.rows.filter(isLeftOut);
  const notReached = left.filter(isNotReached).length;
  const again = left.length - notReached;
  return {
    title: S.captured(batch.rows.length - left.length, batch.rows.length),
    detail: [
      outcome,
      again && S.needAnotherGo(again),
      notReached && S.notReached(notReached),
      batch.ms && tookText(batch.ms),
      rendersTotal && S.alsoRendered(renders.finished),
      rendersTotal && renders.failed && S.rendersFailed(renders.failed),
    ].filter(Boolean).join(' '),
    note: batch.obsLine,
  };
}

/** The words of the button that captures the left out `rows` again. */
export function againLabel(rows) {
  const notReached = rows.filter(isNotReached).length;
  return notReached && notReached < rows.length ? S.captureOther(rows.length) : S.captureAgain(rows.length, notReached > 0);
}
