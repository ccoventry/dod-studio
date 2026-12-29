// clips_page_logic.js
// What the new look's Clips page lists and says, with no DOM (clips_page.js and the
// files it draws with). A clip is a highlight that is part of the project
// (take_index.js's isClipInProject); here also every ticked one, since the next batch
// takes it, and a skipped one with a take, since the take is still on the disk.

import { CURATION, isClipInProject, isRangeModified, isSkipped, streakUid } from './take_index.js';
import { capturedAtOf, captureOf } from './take_record.js';
import { isHudRender, rendersOf } from './take_renders.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { JOB_STATUS } from './render_jobs.js';
import { HUD_STREAM } from './vegas_edl.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;
const { PENDING, CAPTURED, RENDERED } = HIGHLIGHT_STATUS;

/** The tab of the clips marked Maybe, which no status names. */
export const MAYBE_TAB = 'maybe';

/** The tabs over the list: every clip, then one per status, in the order work goes, and
 *  the Maybes. */
export const CLIP_TABS = [
  { id: '', label: S.TAB_ALL },
  { id: PENDING, label: PENDING },
  { id: CAPTURED, label: CAPTURED },
  { id: RENDERED, label: RENDERED },
  { id: MAYBE_TAB, label: STRINGS.HIGHLIGHTS.CURATION_MAYBE },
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

/** Whether a clip is marked Maybe now: one that `waits` can have been answered since. */
export const isMaybe = ({ streak }) => streak.curation === CURATION.MAYBE;

/** Whether nothing was done yet about a clip marked Maybe: no tick, no take, no status. */
const isUndecided = (streak, keys) => streak.curation === CURATION.MAYBE && streak.selected !== true && !keys.length && clipStatus(streak) === PENDING;

/**
 * The page's clips in the demos' order: `{ demo, streak, uid, keys, counted, waits }`.
 * `kept` holds highlights listed whatever they are now, and whether they were outside the
 * Maybe tab: one unticked or skipped here stays in reach, where it was, until the page is
 * left. `waits`: it is under the Maybe tab only, as nothing was done about it yet.
 * `counted`: it is a clip in every number but that tab's; a skipped one is listed for its
 * take only.
 */
export function collectClips(demos, takeIndex, kept = new Map()) {
  const takes = takesByClip(takeIndex);
  return (demos || []).flatMap((demo) => (demo.streaks || []).flatMap((streak) => {
    const uid = streakUid(demo.path, streak);
    const keys = takes.get(uid) || [];
    const isClip = !isSkipped(streak) && (streak.selected === true || isClipInProject(demo.path, streak, takes));
    const undecided = isClip && isUndecided(streak, keys);
    const listed = isClip || streak.selected === true || kept.has(streak) || keys.length > 0;
    if (!listed) return [];
    const waits = kept.get(streak) === false ? undecided || !isClip : undecided && !kept.has(streak);
    return [{ demo, streak, uid, keys, counted: isClip && !undecided, waits }];
  }));
}

/** Whether `clip` is under the tab `tab`. */
export function isUnderTab(clip, tab) {
  if (tab === MAYBE_TAB) return clip.waits || isMaybe(clip);
  return !clip.waits && (!tab || clipStatus(clip.streak) === tab);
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

/** The newest finished render of a clip's takes, for its video, or null. The HUD's own is
 *  not the clip's. A listed one that is in no history has only its path. */
export function videoOf(takeIndex, keys, byTake) {
  for (const key of keys) {
    const listed = byTake.get(key)?.find((job) => job.status === JOB_STATUS.FINISHED && job.output_path && job.stream !== HUD_STREAM);
    if (listed) return listed.history?.findLast((render) => render.output_path === listed.output_path) ?? { output_path: listed.output_path };
    const recorded = rendersOf(takeIndex, key).findLast((render) => !render.forgotten && !isHudRender(render));
    if (recorded) return recorded;
  }
  return null;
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

/** What the row of a clip says of its kills: `Thompson ×4 · Colt`, and `, kills 2–5 of 6`
 *  after it for one that is cut. */
export function killsLine(streak) {
  const { range, weapons } = killsWords(streak);
  if (!weapons) return range;
  return isRangeModified(streak) ? S.weaponsOfCut(weapons, range) : weapons;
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
  counts[MAYBE_TAB] = clips.filter(isMaybe).length;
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

/** The tick bar's words for the `ticked` clips, `hidden` of them not shown. */
export function tickWords({ ticked, hidden }) {
  return ticked ? S.ticked(ticked, hidden) : S.NONE_TICKED;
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
