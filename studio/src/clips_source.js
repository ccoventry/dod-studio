// clips_source.js
// The clips the new look's Clips page lists, and what is known of each: the project's
// highlights and takes, described by clips_page_logic.js, beside the render list's rows
// of their takes, with the marks and pictures the Render tab made for them.

import { clipNameFor } from './clip_name.js';
import { getClipNameTemplate } from './clip_name_ui.js';
import { clipView } from './clip_view.js';
import { collectClips, jobsByTake, NO_RECORDER } from './clips_page_logic.js';
import { highlightStartSeconds } from './highlight_time.js';
import { queueRecorderOf } from './master_pane.js';
import { renderJobs } from './render_pane.js';
import { find } from './shell_nodes.js';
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

const jobRow = (job) => find(`#render-jobs-tbody tr[data-job-id="${CSS.escape(job.id)}"]`);

/** What the check of a take found wrong with it, `{ label, title }`, or null. */
function warningOf(job) {
  const chip = jobRow(job)?.querySelector('.rj-check-warn');
  return chip ? { label: chip.textContent, title: chip.title } : null;
}

/** @param {object} app  getDemos(), getTakeIndex(), getProjectTeams() */
export function createClipsSource({ getDemos, getTakeIndex, getProjectTeams }) {
  let clips = [];
  let byTake = new Map();
  // Highlights that stay listed whatever they are now.
  const kept = new Set();

  const jobsOf = (clip) => byTake.get(clip.keys[0]) ?? [];
  return {
    all: () => clips,
    ticked: () => clips.filter(({ streak }) => streak.selected === true),
    byTake: () => byTake,
    /** The render list's rows of the clip's newest take. */
    jobsOf,
    viewOf: (clip) => clipView(clip, { takeIndex: getTakeIndex(), byTake, warningOf }),
    /** The render list's picture of the newest take, or null. */
    thumbOf: (clip) => jobsOf(clip).map((job) => jobRow(job)?.querySelector('img.rj-thumb')).find(Boolean) ?? null,
    /** Reads the project again. */
    collect() {
      const teams = getProjectTeams();
      clips = collectClips(getDemos(), getTakeIndex(), kept).map((clip) => describe(clip, teams));
    },
    /** Reads the render list again. */
    readRenders() { byTake = jobsByTake(renderJobs()); },
    /** Keeps what is listed now until letGo(), whatever is changed on it. */
    keepAll() { clips.forEach(({ streak }) => kept.add(streak)); },
    letGo() { kept.clear(); },
  };
}
