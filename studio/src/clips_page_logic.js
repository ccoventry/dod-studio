// clips_page_logic.js
// What the new look's Clips page lists and says, with no DOM (clips_page.js and the
// files it draws with). A clip is a highlight that is part of the project
// (take_index.js's isClipInProject); here also every ticked one, since the next batch
// takes it, and a skipped one with a take, since the take is still on the disk.

import { CURATION, isClipInProject, isSkipped, streakUid } from './take_index.js';
import { capturedAtOf, captureOf } from './take_record.js';
import { rendersOf } from './take_renders.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { JOB_STATUS } from './render_jobs.js';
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

/** uid -> its take keys, the newest first. */
function takesByClip(takeIndex) {
  const takes = new Map();
  Object.entries(takeIndex || {}).forEach(([key, uids]) => uids.forEach((uid) => {
    if (!takes.has(uid)) takes.set(uid, []);
    takes.get(uid).push(key);
  }));
  const when = (key) => capturedAtOf(takeIndex, key) ?? 0;
  takes.forEach((keys) => { if (keys.length > 1) keys.sort((a, b) => when(b) - when(a) || b.localeCompare(a)); });
  return takes;
}

/**
 * The page's clips in the demos' order: `{ demo, streak, uid, keys }`. `kept` holds
 * highlights listed whatever they are now: one unticked or skipped here stays in
 * reach until the page is left.
 */
export function collectClips(demos, takeIndex, kept = new Set()) {
  const takes = takesByClip(takeIndex);
  return (demos || []).flatMap((demo) => (demo.streaks || []).flatMap((streak) => {
    const uid = streakUid(demo.path, streak);
    const listed = streak.selected === true || kept.has(streak) || isClipInProject(demo.path, streak, takes)
      || (isSkipped(streak) && takes.has(uid));
    return listed ? [{ demo, streak, uid, keys: takes.get(uid) || [] }] : [];
  }));
}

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

/** The folder of a clip's newest take that has one: the render list's, else the project's. */
export function takeFolderOf(takeIndex, keys, byTake) {
  for (const key of keys) {
    const folder = byTake.get(key)?.find((job) => job.take_folder)?.take_folder || captureOf(takeIndex, key)?.take_folder;
    if (folder) return { key, folder };
  }
  return null;
}

/** The newest finished video of a clip's takes, or ''. */
export function videoOf(takeIndex, keys, byTake) {
  for (const key of keys) {
    const listed = byTake.get(key)?.find((job) => job.status === JOB_STATUS.FINISHED && job.output_path);
    const path = listed?.output_path || rendersOf(takeIndex, key).at(-1)?.output_path;
    if (path) return path;
  }
  return '';
}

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

/** Whether `clip` passes everything over the list but the tabs. `recorder` and `demo`
 *  are '' for any. */
export function passesFilters(clip, { search, recorder, demo }) {
  return (!recorder || clip.recorder === recorder) && (!demo || clip.demo.path === demo) && matchesSearch(clip.text, search);
}

/** How many of `clips` each tab lists, by its id. */
export function tabCounts(clips) {
  const counts = Object.fromEntries(CLIP_TABS.map((tab) => [tab.id, 0]));
  clips.forEach(({ streak }) => { counts[clipStatus(streak)] += 1; });
  counts[''] = clips.length;
  return counts;
}

const WORK_ORDER = [PENDING, CAPTURED, RENDERED];

/** `clips` in the order asked for; equal ones keep the demos' order. */
export function sortClips(clips, sort, takeIndex) {
  const taken = ({ keys }) => (keys.length ? capturedAtOf(takeIndex, keys[0]) ?? 1 : 0);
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

/** What the main button does and on how many clips, with why not when it can't:
 *  `{ mode, count, reason }`. `rendersAfter`: the settings render what a batch captures. */
export function runState({ renderOnly, rendersAfter, ticked, toRender, needsScan, captureReason, renderReason }) {
  const none = needsScan ? S.NEEDS_SCAN : S.NOTHING_TO_RENDER;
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
