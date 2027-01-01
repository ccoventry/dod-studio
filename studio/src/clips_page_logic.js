// clips_page_logic.js
// What the new look's Clips page lists and says, with no DOM (clips_page.js and the
// files it draws with). A clip is a highlight that is part of the project
// (take_index.js's isClipInProject); here also every ticked one, since the next batch
// takes it, and a skipped one with a take, since the take is still on the disk.

import { CURATION, isClipInProject, isSkipped, streakUid } from './take_index.js';
import { capturedAtOf, captureOf, isTakeGone } from './take_record.js';
import { isHudRender, rendersOf } from './take_renders.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { JOB_STATUS } from './render_jobs.js';
import { HUD_STREAM } from './vegas_edl.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;
const { PENDING, CAPTURED, RENDERED } = HIGHLIGHT_STATUS;

/** The tabs over the list: every clip, then one per status, in the order work goes. */
export const CLIP_TABS = [
  { id: '', label: S.TAB_ALL },
  { id: PENDING, label: PENDING },
  { id: CAPTURED, label: CAPTURED },
  { id: RENDERED, label: RENDERED },
];

export const CLIP_SORT = { DEMOS: 'demos', NAME: 'name', KILLS: 'kills', TAKE: 'take', STATUS: 'status' };

/** The Recorded by choice for demos that name no recorder. */
export const NO_RECORDER = '-';

/** A clip with no status yet waits for its capture, so it is Pending here. */
export function clipStatus(streak) {
  return streak.status === CAPTURED || streak.status === RENDERED ? streak.status : PENDING;
}

/** Compares two take keys, the one captured last first. */
function byNewest(takeIndex) {
  const when = (key) => capturedAtOf(takeIndex, key) ?? 0;
  return (a, b) => when(b) - when(a) || b.localeCompare(a);
}

/** A clip's `keys` by when they were captured, with no heed to which are gone. */
function byCapture(takeIndex, keys) {
  return keys.some((key) => isTakeGone(takeIndex, key)) ? [...keys].sort(byNewest(takeIndex)) : keys;
}

/** uid -> its take keys, the newest first and those whose take is gone after the rest,
 *  so the first is the one to render, open or delete. */
function takesByClip(takeIndex) {
  const takes = new Map();
  Object.entries(takeIndex || {}).forEach(([key, uids]) => uids.forEach((uid) => {
    if (!takes.has(uid)) takes.set(uid, []);
    takes.get(uid).push(key);
  }));
  const newest = byNewest(takeIndex);
  const gone = (key) => Number(isTakeGone(takeIndex, key));
  takes.forEach((keys) => { if (keys.length > 1) keys.sort((a, b) => gone(a) - gone(b) || newest(a, b)); });
  return takes;
}

/**
 * The page's clips in the demos' order: `{ demo, streak, uid, keys, counted }`. `kept`
 * holds highlights listed whatever they are now: one unticked or skipped here stays in
 * reach until the page is left. `counted`: it is a clip in every number shown; a skipped
 * one is listed for its take only.
 */
export function collectClips(demos, takeIndex, kept = new Set()) {
  const takes = takesByClip(takeIndex);
  return (demos || []).flatMap((demo) => (demo.streaks || []).flatMap((streak) => {
    const uid = streakUid(demo.path, streak);
    const counted = !isSkipped(streak) && (streak.selected === true || isClipInProject(demo.path, streak, takes));
    const listed = counted || streak.selected === true || kept.has(streak) || takes.has(uid);
    return listed ? [{ demo, streak, uid, keys: takes.get(uid) || [], counted }] : [];
  }));
}

/** How many clips the sidebar says the project has: as many as the page counts. */
export const countPageClips = (demos, takeIndex) => collectClips(demos, takeIndex).filter((clip) => clip.counted).length;

/** Whether a clip is drawn greyed: skipped, or a take of one marked Maybe. */
export function isDimmed({ streak, keys }) {
  return isSkipped(streak) || (streak.curation === CURATION.MAYBE && keys.length > 0);
}

/** The render list's rows by take key. */
export function jobsByTake(jobs) {
  const byTake = new Map();
  (jobs || []).forEach((job) => {
    if (!job.take_key) return;
    if (!byTake.has(job.take_key)) byTake.set(job.take_key, []);
    byTake.get(job.take_key).push(job);
  });
  return byTake;
}

/** The `clips` with a take among the render list's rows `jobs`. Any take, not the newest
 *  alone: the one a batch rendered can be deleted since, with an older one still there. */
export function clipsOfJobs(jobs, clips) {
  const takes = new Set(jobs.map((job) => job.take_key));
  return clips.filter(({ keys }) => keys.some((key) => takes.has(key)));
}

/** What the renders of one take are doing, `{ kind, percent }`, or null for nothing to
 *  say. A take can have two rows (the HUD's own video): the busiest one speaks. A row
 *  waits only while a batch runs (`running`): one a scan put there waits for a press. */
export function renderState(jobs, running) {
  const of = (status) => (jobs || []).filter((job) => job.status === status);
  const rendering = of(JOB_STATUS.RENDERING);
  if (rendering.length) {
    const sum = rendering.reduce((total, job) => total + (Number(job.progress) || 0), 0);
    return { kind: 'rendering', percent: Math.round(sum / rendering.length) };
  }
  if (running && of(JOB_STATUS.QUEUED).length) return { kind: 'queued' };
  if (of(JOB_STATUS.ERROR).length) return { kind: 'failed' };
  return null;
}

/** Whether a clip had a take and each one it had was deleted. */
export const areTakesGone = (takeIndex, keys) => keys.length > 0 && keys.every((key) => isTakeGone(takeIndex, key));

/** The folder of a clip's newest take that is there and has one: the render list's, else
 *  the project's. */
export function takeFolderOf(takeIndex, keys, byTake) {
  for (const key of keys.filter((one) => !isTakeGone(takeIndex, one))) {
    const folder = byTake.get(key)?.find((job) => job.take_folder)?.take_folder || captureOf(takeIndex, key)?.take_folder;
    if (folder) return { key, folder };
  }
  return null;
}

/** The newest finished render of a clip's takes, gone ones too, for its video, or null.
 *  The HUD's own is not the clip's. A listed one that is in no history has only its path. */
export function videoOf(takeIndex, keys, byTake) {
  for (const key of byCapture(takeIndex, keys)) {
    const listed = byTake.get(key)?.find((job) => job.status === JOB_STATUS.FINISHED && job.output_path && job.stream !== HUD_STREAM);
    if (listed) return listed.history?.findLast((render) => render.output_path === listed.output_path) ?? { output_path: listed.output_path };
    const recorded = rendersOf(takeIndex, key).findLast((render) => !render.forgotten && !isHudRender(render));
    if (recorded) return recorded;
  }
  return null;
}

/** The take that says whether a clip is done with: its newest one, but for those deleted
 *  with no video to show for it. Undefined for none. */
export const decidingTake = (takeIndex, keys, byTake) =>
  byCapture(takeIndex, keys).find((key) => !isTakeGone(takeIndex, key) || videoOf(takeIndex, [key], byTake));

/** The take a clip's row speaks of: the one to render, or, of a clip that is rendered,
 *  the one that says so, which can be gone with an older one still there. */
export const shownTake = ({ streak, keys }, takeIndex, byTake) =>
  (clipStatus(streak) === RENDERED ? decidingTake(takeIndex, keys, byTake) : undefined) ?? keys[0];

/** Whether a take is one for Blender (AGR), which has no picture to render here. */
export const isBlenderTake = (takeIndex, take) => captureOf(takeIndex, take?.key)?.capture_mode === 'agr';

/** Whether Render takes this clip: captured, not rendered, and not in hand already. */
export function canRender({ streak, take, state, forBlender }) {
  return !!take && !forBlender && clipStatus(streak) === CAPTURED && !['starting', 'rendering', 'queued'].includes(state?.kind);
}

function weaponsText(kills) {
  const counts = new Map();
  kills.forEach(([, , weapon]) => {
    const name = String(weapon || '').replace(/^Weapon::/, '').trim() || STRINGS.ANALYZER.WEAPON_UNKNOWN;
    counts.set(name, (counts.get(name) || 0) + 1);
  });
  return [...counts].map(([name, count]) => (count > 1 ? S.weaponCount(name, count) : name)).join(' · ');
}

/** `Kills 2–5 of 6` and `Thompson ×4 · Colt`, for the clip's Kill Range. */
export function killsWords(streak) {
  const kills = streak.kills || [];
  if (!kills.length) return { range: STRINGS.HIGHLIGHTS.fallbackKillCount(Number(streak.kill_count) || 0), weapons: '' };
  const last = kills.length - 1;
  const end = Math.min(streak.end_index ?? last, last);
  const start = Math.min(streak.start_index ?? 0, end);
  return { range: S.killRange(start + 1, end + 1, kills.length), weapons: weaponsText(kills.slice(start, end + 1)) };
}

/** Whether every word of `search` is somewhere in the clip's `text`, both in lower case. */
export function matchesSearch(text, search) {
  return search.toLowerCase().trim().split(/\s+/).every((word) => text.includes(word));
}

/** The Demo filter's value for `paths`: one demo, or a half's parts (a path has no line
 *  break in it). '' for any. */
export const demoChoice = (paths) => paths.join('\n');

/** Whether `clip` passes everything over the list but the tabs. `recorder` and `demo`
 *  (demoChoice's) are '' for any. */
export function passesFilters(clip, { search, recorder, demo }) {
  return (!recorder || clip.recorder === recorder) && (!demo || demo.split('\n').includes(clip.demo.path)) && matchesSearch(clip.text, search);
}

/** How many clips each tab has, by its id. */
export function tabCounts(clips) {
  const counts = Object.fromEntries(CLIP_TABS.map((tab) => [tab.id, 0]));
  const counted = clips.filter((clip) => clip.counted);
  counted.forEach(({ streak }) => { counts[clipStatus(streak)] += 1; });
  counts[''] = counted.length;
  return counts;
}

const WORK_ORDER = [PENDING, CAPTURED, RENDERED];

/** `clips` in the order asked for; equal ones keep the demos' order. */
export function sortClips(clips, sort, { takeIndex, byTake }) {
  const taken = (clip) => (clip.keys.length ? capturedAtOf(takeIndex, shownTake(clip, takeIndex, byTake)) ?? 1 : 0);
  const compare = {
    [CLIP_SORT.NAME]: (a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }),
    [CLIP_SORT.KILLS]: (a, b) => (b.streak.kill_count || 0) - (a.streak.kill_count || 0),
    [CLIP_SORT.TAKE]: (a, b) => taken(b) - taken(a),
    [CLIP_SORT.STATUS]: (a, b) => WORK_ORDER.indexOf(clipStatus(a.streak)) - WORK_ORDER.indexOf(clipStatus(b.streak)),
  }[sort];
  return compare ? [...clips].sort(compare) : clips;
}

/** The tick bar's words for the `ticked` ones of `total` clips, `hidden` of them not shown. */
export function tickWords({ ticked, total, hidden }) {
  return ticked ? S.ticked(ticked, total, hidden) : S.NONE_TICKED;
}

/** The main button's three jobs. Capture's two follow the setting "When a batch
 *  finishes"; Render is this page's own. */
export const RUN = { CAPTURE_AND_RENDER: 'both', CAPTURE: 'capture', RENDER: 'render' };

/** How many of `clips` a capture records once more: they have a take, or are said to. */
export const capturedBefore = (clips) => clips.filter(({ streak, keys }) => keys.length > 0 || clipStatus(streak) !== PENDING).length;

/** Capture's two readouts (`Required: 21.63 GB`, `Capture Output Free: 476.8 GB`) as this
 *  page words them. One that holds no size, such as an error, is left as it is. */
export function roomTexts(required, free) {
  const sizeIn = (text) => text.match(/[\d.,]+ GB/)?.[0];
  return [sizeIn(required) ? S.roomNeeded(sizeIn(required)) : required, sizeIn(free) ? S.roomFree(sizeIn(free)) : free];
}

/** What the main button does and on how many clips, with why not when it can't:
 *  `{ mode, count, reason }`. `rendersAfter`: the settings render what a batch captures. */
export function runState({ renderOnly, rendersAfter, ticked, toRender, needsScan, takeDeleted, captureReason, renderReason }) {
  const noTake = takeDeleted ? S.TICKED_TAKE_DELETED : S.NOTHING_TO_RENDER;
  const none = needsScan ? S.NEEDS_SCAN : noTake;
  if (renderOnly) return { mode: RUN.RENDER, count: toRender, reason: toRender ? renderReason : none };
  return { mode: rendersAfter ? RUN.CAPTURE_AND_RENDER : RUN.CAPTURE, count: ticked, reason: captureReason };
}

/** What becomes of the `waiting` takes in the render list that the main button isn't
 *  asked for, or '' for nothing to say. While a batch `running` renders them anyway. */
export function waitingText({ mode, waiting, running, whileCapturing }) {
  if (!waiting || running || mode === RUN.CAPTURE) return '';
  if (mode === RUN.RENDER) return S.waitingAsksFirst(waiting);
  // Each clip's render starts whatever waits; "When a batch finishes" waits for them.
  return whileCapturing ? S.waitingRenderToo(waiting) : S.waitingHoldsUp(waiting);
}
