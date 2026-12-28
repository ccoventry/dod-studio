// clip_view.js
// What one row of the new look's Clips page says about its clip, with no DOM
// (clip_row.js draws it): its words, its status, what its take or its render is
// doing, and the one thing the row's button does next.

import {
  canRender, clipStatus, isDimmed, killsWords, renderState, takeFolderOf, videoOf,
} from './clips_page_logic.js';
import { CURATION } from './take_index.js';
import { captureOf } from './take_record.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { formatWhen } from './render_history.js';
import { noSoundMark } from './no_sound_take.js';
import { partialTakeMark } from './partial_take.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

/** What a row's button or menu can do to its clip's take. */
export const CLIP_ACTION = { RENDER: 'render', CANCEL: 'cancel', VIDEO: 'video' };

/** The row's one button, or null for a clip with nothing to do but be captured. */
function mainAction({ state, take, video, status }) {
  if (state?.kind === 'rendering' || state?.kind === 'queued') return { id: CLIP_ACTION.CANCEL, label: S.CANCEL_RENDER };
  if (state?.kind === 'failed' && take) return { id: CLIP_ACTION.RENDER, label: S.RENDER_AGAIN };
  if (video && status === HIGHLIGHT_STATUS.RENDERED) return { id: CLIP_ACTION.VIDEO, label: S.SHOW_VIDEO, title: S.SHOW_VIDEO_TITLE };
  if (take && status === HIGHLIGHT_STATUS.CAPTURED) return { id: CLIP_ACTION.RENDER, label: S.RENDER };
  return null;
}

/** The line under the status: the render at work, else the newest take. */
function stateLine({ state, keys, takeIndex }) {
  if (state?.kind === 'rendering') return { text: S.rendering(state.percent) };
  if (state?.kind === 'queued') return { text: S.WAITING };
  if (state?.kind === 'failed') return { text: S.RENDER_FAILED, problem: true };
  if (!keys.length) return null;
  const at = captureOf(takeIndex, keys[0])?.captured_at;
  const name = keys[0].split('/').pop();
  // The day in the row, and the time too where the row is pointed at.
  return at ? { text: S.takeOf(name, formatWhen(at).split(' ')[0]), title: formatWhen(at) } : { text: name };
}

/** What is wrong with the newest take, `[{ label, title }]`: the Render tab's own marks,
 *  and `warningOf(job)`, what its checks found. */
function takeProblems(jobs, warningOf) {
  const marks = (jobs || []).flatMap((job) => [partialTakeMark(job.partial), noSoundMark(job), warningOf(job)]).filter(Boolean);
  // Both rows of a take with the HUD's own video say the same of it.
  return marks.filter((mark, i) => marks.findIndex((other) => other.label === mark.label) === i);
}

/**
 * @param {object} clip  clips_page_logic.js's, with the `name`, `player`, `mapName` and
 *   `time` clips_page.js gave it.
 * @param {object} now  takeIndex, byTake (jobsByTake) and warningOf(job)
 */
export function clipView(clip, { takeIndex, byTake, warningOf }) {
  const { streak, keys, demo } = clip;
  const jobs = byTake.get(keys[0]);
  const state = renderState(jobs);
  const status = clipStatus(streak);
  const take = takeFolderOf(takeIndex, keys, byTake);
  const video = videoOf(takeIndex, keys, byTake);
  const maybe = streak.curation === CURATION.MAYBE ? STRINGS.HIGHLIGHTS.CURATION_MAYBE : '';
  const skipped = streak.curation === CURATION.SKIP ? STRINGS.HIGHLIGHTS.CURATION_SKIP : '';
  return {
    name: clip.name,
    kills: Number(streak.kill_count) || 0,
    about: [clip.player, clip.mapName, maybe || skipped].filter(Boolean).join(' · '),
    note: String(streak.notes || '').trim(),
    demoName: demo.name || demo.path,
    demoMissing: !!demo.missing,
    time: clip.time,
    ...killsWords(streak),
    status,
    byHand: streak.statusByHand === true,
    line: stateLine({ state, keys, takeIndex }),
    problems: takeProblems(jobs, warningOf),
    action: mainAction({ state, take, video, status }),
    renderable: canRender({ streak, take, state }),
    busy: state?.kind === 'rendering' || state?.kind === 'queued',
    failed: state?.kind === 'failed',
    dimmed: isDimmed(clip),
    locked: streak.curation === CURATION.SKIP,
    take,
    video,
  };
}
