// clips_source.js
// The clips the new look's Clips page lists, and what is known of each: the project's
// highlights and takes, described by clips_page_logic.js, beside the render list's rows
// of their takes, with the marks and pictures the Render tab made for them.

import { clipNameFor } from './clip_name.js';
import { getClipNameTemplate } from './clip_name_ui.js';
import { clipView } from './clip_view.js';
import { collectClips, jobsByTake, NO_RECORDER, renderState } from './clips_page_logic.js';
import { highlightStartSeconds } from './highlight_time.js';
import { queueRecorderOf } from './master_pane.js';
import { isRenderBatchRunning, isTakeStarting, renderJobs } from './render_pane.js';
import { find } from './shell_nodes.js';
import { isSkipped } from './take_index.js';
import { clockFloor } from './time_format.js';

/** Gives `clip` its name, who and where it is, its time, and the text a search reads. */
function describe(clip, projectTeams) {
  const { demo, streak } = clip;
  const recorder = queueRecorderOf(demo);
  const recorderName = String(recorder?.name || '').trim() || recorder?.id || '';
  const player = String(streak.target_player || '').trim() || recorderName;
  const mapName = String(demo.map_name || '').trim();
  const { name } = clipNameFor(demo, streak, getClipNameTemplate(), { projectTeams });
  const weapons = new Set((streak.kills || []).map((kill) => String(kill[2] || '').replace(/^Weapon::/, '')));
  return Object.assign(clip, {
    name, player, mapName, recorderName,
    recorder: recorder?.id ?? NO_RECORDER,
    time: clockFloor(highlightStartSeconds(streak, demo.tickrate)),
    text: [name, demo.name || demo.path, mapName, player, recorderName, streak.notes, ...weapons].join('\n').toLowerCase(),
  });
}

/** @param {object} app  getDemos(), getTakeIndex(), getProjectTeams(), and batch
 *   (clips_batch.js) for where a clip is in the running batch and what the last says of it. */
export function createClipsSource({ getDemos, getTakeIndex, getProjectTeams, batch }) {
  let clips = [];
  let byTake = new Map();
  // The render list's rows in the page by job id, and what each clip's row says: both
  // read once per readRenders(), as every draw asks for each clip's.
  let jobRows = new Map();
  let views = new Map();
  // Highlights that stay listed whatever they are now, and whether outside the Maybe tab.
  const kept = new Map();

  const jobsOf = (clip) => byTake.get(clip.keys[0]) ?? [];

  /** What the check of a take found wrong with it, `{ label, title }`, or null. */
  function warningOf(job) {
    const chip = jobRows.get(job.id)?.querySelector('.rj-check-warn');
    return chip ? { label: chip.textContent, title: chip.title } : null;
  }

  /** What the renders of one take are doing: renderState()'s, or that it is `starting`. */
  const workOf = (key) => (isTakeStarting(key) ? { kind: 'starting' } : renderState(byTake.get(key), isRenderBatchRunning()));

  function viewOf(clip) {
    if (!views.has(clip)) {
      views.set(clip, clipView(clip, {
        takeIndex: getTakeIndex(), byTake, warningOf, running: isRenderBatchRunning(), isStarting: isTakeStarting,
        spot: batch.spotOf(clip.uid), trouble: batch.troubleOf(clip.uid),
      }));
    }
    return views.get(clip);
  }

  return {
    all: () => clips,
    /** Those the next batch takes: a skipped one is left out of it, ticked or not. */
    ticked: () => clips.filter(({ streak }) => streak.selected === true && !isSkipped(streak)),
    byTake: () => byTake,
    /** The render list's rows of the clip's newest take. */
    jobsOf,
    workOf,
    viewOf,
    /** The render list's picture of the newest take, or null. */
    thumbOf: (clip) => jobsOf(clip).map((job) => jobRows.get(job.id)?.querySelector('img.rj-thumb')).find(Boolean) ?? null,
    /** Reads the project again. */
    collect() {
      const teams = getProjectTeams();
      clips = collectClips(getDemos(), getTakeIndex(), kept).map((clip) => describe(clip, teams));
    },
    /** Reads the render list again. */
    readRenders() {
      byTake = jobsByTake(renderJobs());
      jobRows = new Map([...find('#render-jobs-tbody').rows].map((row) => [row.dataset.jobId, row]));
      views = new Map();
    },
    /** Keeps what is listed now until letGo(), whatever is changed on it. */
    keepAll() { clips.forEach(({ streak, waits }) => kept.set(streak, !waits)); },
    letGo() { kept.clear(); },
  };
}
