// clip_takes.js
// Which takes the new look's Clips page deletes and what its question has to say of
// them, and which clips count as rendered for its Tick menu, with no DOM.

import { clipStatus, isBlenderTake } from './clips_page_logic.js';
import { finishedTakeFolders } from './render_selection.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { renderingTakeFolders } from './take_delete.js';
import { resolveTake } from './take_index.js';
import { isHudRender, rendersOf } from './take_renders.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;

/** How many clips the question names before it only counts them. */
const NAMED = 3;

const foldersOf = (jobs) => jobs.map((job) => job.take_folder).filter(Boolean);

/**
 * The takes of `clips` a delete can move: those the render list holds, since Studio
 * deletes no other, but not one that renders. `{ folders, rendering }`, `rendering` when
 * one was left out for that.
 */
export function takesToDelete(clips, { byTake, jobs }) {
  const listed = new Set(foldersOf(clips.flatMap(({ keys }) => keys.flatMap((key) => byTake.get(key) ?? []))));
  const busy = renderingTakeFolders(jobs);
  const folders = [...listed].filter((folder) => !busy.has(folder));
  return { folders, rendering: folders.length < listed.size };
}

/** Whether none of the takes `keys` can ever be deleted here: no scan lists one for Blender. */
export const areAllForBlender = (keys, takeIndex) => keys.every((key) => isBlenderTake(takeIndex, { key }));

/**
 * What a delete of the takes `keys`, all on the disk, says of those not in `folders`,
 * the ones it moves: the render list doesn't have them, or they render.
 */
export function stayingNotes(keys, folders, { byTake, takeIndex }) {
  const listed = (key) => foldersOf(byTake.get(key) ?? []);
  const unlisted = keys.filter((key) => !listed(key).length);
  const forBlender = unlisted.filter((key) => isBlenderTake(takeIndex, { key })).length;
  const rendering = keys.filter((key) => listed(key).length && !listed(key).some((folder) => folders.includes(folder))).length;
  return [
    rendering && S.renderingStay(rendering),
    forBlender && S.blenderStay(forBlender),
    unlisted.length > forBlender && S.unlistedStay(unlisted.length - forBlender),
  ].filter(Boolean);
}

/**
 * What to know before `folders` go: how many have no finished video, and which clips not
 * in `clips` lose their take too, since one take can hold several.
 * @param {object} page  jobs, takeIndex and all the page's clips, for their names
 */
export function deleteNotes(clips, folders, { jobs, takeIndex, all }) {
  const finished = new Set(finishedTakeFolders(jobs));
  const without = folders.filter((folder) => !finished.has(folder)).length;
  const going = new Set(folders);
  const keys = new Set(jobs.filter((job) => going.has(job.take_folder)).map((job) => job.take_key));
  const asked = new Set(clips.map(({ uid }) => uid));
  const others = new Set([...keys].flatMap((key) => resolveTake(takeIndex, key)).filter((uid) => !asked.has(uid)));
  const names = all.filter(({ uid }) => others.has(uid)).map(({ name }) => name);
  return [
    without && S.takesWithoutVideo(without, folders.length),
    others.size && S.alsoLoseTheirTake(names.slice(0, NAMED), others.size),
  ].filter(Boolean);
}

/** Whether a clip's status is Rendered and its newest take is the rendered one: one
 *  captured again since, or whose video is gone, isn't done with. */
export function isRendered({ streak, keys }, { byTake, takeIndex, finished }) {
  if (clipStatus(streak) !== HIGHLIGHT_STATUS.RENDERED) return false;
  if (!keys.length) return true;
  const listed = byTake.get(keys[0]);
  return listed ? foldersOf(listed).some((folder) => finished.has(folder)) : rendersOf(takeIndex, keys[0]).some((render) => !render.forgotten && !isHudRender(render));
}
