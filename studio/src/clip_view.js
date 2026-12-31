// clip_view.js
// What one row of the new look's Clips page says about its clip, with no DOM
// (clip_row.js draws it): its words, its status, what its take or its render is
// doing, and the one thing the row's button does next.

import {
  canRender, clipStatus, isBlenderTake, isDimmed, killsLine, renderState, takeFolderOf, videoOf,
} from './clips_page_logic.js';
import { SPOT } from './clip_batch.js';
import { changedSinceCapture } from './captured_range.js';
import { CURATION } from './take_index.js';
import { capturedAtOf } from './take_record.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { formatWhen } from './render_history.js';
import { noSoundMark } from './no_sound_take.js';
import { partialTakeMark } from './partial_take.js';
import { stopsShortMark } from './stops_short.js';
import { dayText } from './time_format.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;
const B = STRINGS.CLIPS_BATCH;

/** What a row's button or menu can do to its clip's take. */
export const CLIP_ACTION = { RENDER: 'render', CANCEL: 'cancel', VIDEO: 'video' };

/** The row's one button, or null for a clip with nothing to do but be captured. */
function mainAction({ state, take, video, status, renderTitle }) {
  // Off until its render is there to cancel.
  if (state?.kind === 'starting') return { id: CLIP_ACTION.RENDER, label: S.RENDER, off: true };
  if (state?.kind === 'rendering' || state?.kind === 'queued') return { id: CLIP_ACTION.CANCEL, label: S.CANCEL_RENDER };
  if (state?.kind === 'failed' && take) return { id: CLIP_ACTION.RENDER, label: S.RENDER_AGAIN, title: renderTitle };
  if (video && status === HIGHLIGHT_STATUS.RENDERED) return { id: CLIP_ACTION.VIDEO, label: S.SHOW_VIDEO, title: S.SHOW_VIDEO_TITLE };
  if (take && status === HIGHLIGHT_STATUS.CAPTURED) return { id: CLIP_ACTION.RENDER, label: S.RENDER, title: renderTitle };
  return null;
}

/** The line under the status: what the render is doing, or null. `live`: its text changes
 *  many times a second, and nothing else in the row with it. */
function stateLine(state) {
  if (state?.kind === 'starting') return { text: S.STARTING };
  if (state?.kind === 'rendering') return { text: S.rendering(state.percent), live: true };
  if (state?.kind === 'queued') return { text: S.WAITING };
  return state?.kind === 'failed' ? { text: S.RENDER_FAILED, problem: true } : null;
}

/** When its newest take was captured, `{ text, title }` with the time and the take's name
 *  in the tooltip, or null. A take from before that was kept has only its name to say. */
function captureDay(keys, takeIndex) {
  if (!keys.length) return null;
  const at = capturedAtOf(takeIndex, keys[0]);
  const name = keys[0].split('/').pop();
  return at ? { text: dayText(at, new Date()), title: S.capturedAt(name, formatWhen(at)) } : { text: name, title: '' };
}

/** What is wrong with the newest take, `[{ label, title }]`: the Render tab's own marks,
 *  and `warningOf(job)`, what its checks found. */
function takeProblems(jobs, warningOf) {
  const marks = (jobs || []).flatMap((job) => [partialTakeMark(job.partial), noSoundMark(job), stopsShortMark(job), warningOf(job)]).filter(Boolean);
  // Both rows of a take with the HUD's own video say the same of it.
  return marks.filter((mark, i) => marks.findIndex((other) => other.label === mark.label) === i);
}

/** Where the clip is in the running batch, `{ kind, word, line }`, or null: in its
 *  status's place, as its status is what the batch is about to change. */
function placeInBatch(spot, status) {
  if (!spot) return null;
  if (spot.kind === SPOT.NOW) return { kind: spot.kind, word: B.NOW };
  if (spot.kind === SPOT.NEXT) return { kind: spot.kind, word: B.NEXT };
  if (spot.kind === SPOT.WAITING) return { kind: spot.kind, word: B.waiting(spot.place, spot.total) };
  if (spot.kind === SPOT.SKIPPED) return { kind: spot.kind, word: B.SKIPPED, line: { text: spot.why, problem: true } };
  // Render While Capturing (#861) has checked it by now, or its earlier take says more.
  if (status !== HIGHLIGHT_STATUS.PENDING) return null;
  return { kind: spot.kind, word: B.RECORDED, line: { text: B.RECORDED_LINE } };
}

/** What the last batch says of the clip, as a problem, unless it was captured or marked
 *  so since. */
function batchProblem(trouble, status) {
  if (!trouble || (!trouble.captured && status !== HIGHLIGHT_STATUS.PENDING && trouble.muted)) return [];
  return [{ label: status === HIGHLIGHT_STATUS.PENDING ? B.underPending(trouble.text) : trouble.text, title: trouble.title, muted: trouble.muted }];
}

/** A Kill Range that its take doesn't have, muted: a note on the clip, nothing gone wrong. */
function changedSince(streak) {
  const since = changedSinceCapture(streak);
  return since ? [{ ...since, muted: true }] : [];
}

/** Why its take can't be rendered or opened here, or ''. */
function takeReason({ take, keys, forBlender }) {
  if (forBlender) return S.BLENDER_TAKE;
  if (take) return '';
  return keys.length ? S.NEEDS_SCAN : S.NO_TAKE;
}

/**
 * @param {object} clip  clips_page_logic.js's, with the `name`, `player`, `mapName` and
 *   `time` clips_page.js gave it.
 * @param {object} now  takeIndex, byTake (jobsByTake), warningOf(job), whether a render
 *   batch is `running`, isStarting(key) for a take whose render was just asked for, and
 *   the clip's `spot` in the running capture batch and `trouble` in the last one
 *   (clips_batch.js), each null when there is none
 */
export function clipView(clip, { takeIndex, byTake, warningOf, running, isStarting, spot = null, trouble = null }) {
  const { streak, keys, demo } = clip;
  const jobs = byTake.get(keys[0]);
  const status = clipStatus(streak);
  const take = takeFolderOf(takeIndex, keys, byTake);
  // The take its button acts on, or its newest one while the list knows no folder.
  const state = isStarting(take?.key ?? keys[0]) ? { kind: 'starting' } : renderState(jobs, running);
  const forBlender = isBlenderTake(takeIndex, take);
  const video = videoOf(takeIndex, keys, byTake);
  // Which one its Render takes, once that isn't plain.
  const renderTitle = take && keys.length > 1 ? S.rendersTake(take.key.split('/').pop(), take.key === keys[0]) : '';
  const place = placeInBatch(spot, status);
  const maybe = streak.curation === CURATION.MAYBE ? STRINGS.HIGHLIGHTS.CURATION_MAYBE : '';
  const skipped = streak.curation === CURATION.SKIP ? STRINGS.HIGHLIGHTS.CURATION_SKIP : '';
  return {
    name: clip.name,
    kills: Number(streak.kill_count) || 0,
    about: [clip.player, clip.mapName, clip.time, maybe || skipped].filter(Boolean).join(' · '),
    note: String(streak.notes || '').trim(),
    demoName: demo.name || demo.path,
    weapons: killsLine(streak),
    status,
    place,
    byHand: !place && streak.statusByHand === true,
    line: place ? place.line ?? null : stateLine(state),
    day: place ? null : captureDay(keys, takeIndex),
    problems: [
      ...(demo.missing ? [{ label: S.DEMO_MISSING, title: demo.path }] : []),
      ...(place ? [] : [...changedSince(streak), ...batchProblem(trouble, status), ...takeProblems(jobs, warningOf)]),
    ],
    // A clip in the batch has nothing to do but wait for it.
    action: place ? null : mainAction({ state, take: forBlender ? null : take, video, status, renderTitle }),
    renderTitle,
    renderable: canRender({ streak, take, state, forBlender }),
    renderReason: state?.kind === 'starting' ? S.STARTING : takeReason({ take, keys, forBlender }),
    needsScan: !take && keys.length > 0,
    busy: state?.kind === 'rendering' || state?.kind === 'queued',
    failed: state?.kind === 'failed',
    dimmed: isDimmed(clip),
    locked: streak.curation === CURATION.SKIP,
    take,
    // The folder of a take the last batch left cut short: no clip, but there to look at.
    partial: place ? '' : trouble?.folder ?? '',
    video,
  };
}
