// project_renders.js
//
// Keeps the project's record of its rendered videos (#1264, take_renders.js)
// up to date: a render that finishes is recorded at once, and opening a
// project picks up what the take folders' own histories (#438) hold for the
// takes it knows, so renders made while no project was open, or by a build
// from before the record, join it, and so does word of the takes Studio deleted
// meanwhile (gone_takes.js). There is no temporary session: the take
// folder's file already is the record while no project is loaded.

import { listen } from '@tauri-apps/api/event';
import { takeCaptureStates, logFrontendEvent } from './ipc_bridge.js';
import { captureOf, sessionBeganAt } from './take_record.js';
import { isHudRender, recordRender, recordTakeFolderRenders } from './take_renders.js';
import { renderRecordedLine, rendersPickedUpLine, rendersPickUpFailedLine } from './project_log.js';

const defaultIo = { listen, fetchStates: takeCaptureStates, log: logFrontendEvent, now: () => Date.now() };

/** The takes of `takeIndex` whose folder the project recorded, as
 *  `{ takeKey, folder }`. */
export function knownTakeFolders(takeIndex) {
  return Object.keys(takeIndex || {})
    .map((takeKey) => ({ takeKey, folder: captureOf(takeIndex, takeKey)?.take_folder }))
    .filter((take) => !!take.folder);
}

/** Whether `render`, out of a take's history, can be of that take, whose session began at
 *  `began` (undefined when not known). One that can't is another take's video, which an
 *  older build put there, and doesn't show these highlights (#2365). With the take gone,
 *  only its start tells. */
const canBeOfTake = (render, began) => render.may_be_its_render !== false
  && (began === undefined || render.started_unix_ms >= began);

/**
 * @param {object} app  `getTakeIndex()` the open project's take index,
 *   `markDirty()` to mark the project unsaved, `noteGone(takeKeys)` gone_takes.js's
 *   noteFoundGone. `io` swaps the event listener, the disk check and the activity
 *   log out in tests.
 */
export function createProjectRenders({ getTakeIndex, markDirty, noteGone, io = defaultIo }) {
  /** Records the render `render_take_finished` reports, for a take the
   *  project knows. */
  function noteFinished(payload) {
    const { take_key: takeKey, content_hash: contentHash } = payload || {};
    // The fingerprint taken as the render finished (#1442) rides beside the
    // attempt, which is the take folder's history entry.
    const render = payload?.render && contentHash ? { ...payload.render, content_hash: contentHash } : payload?.render;
    if (!recordRender(getTakeIndex(), takeKey, render)) return;
    io.log(renderRecordedLine(takeKey, render.output_path));
    markDirty();
  }

  /** Starts recording every render that finishes. */
  function startRecording() {
    Promise.resolve(io.listen('render_take_finished', (event) => noteFinished(event.payload)))
      .catch((err) => console.error('Failed to register render_take_finished listener (project renders):', err));
  }

  /**
   * Reads the render history of every take folder the open project knows and
   * records the finished renders it doesn't have yet, and which takes Studio
   * deleted. Runs after a project
   * opens, in the background: the project is usable while it reads, and its
   * answer is dropped if another project opened meanwhile. Resolves to
   * `{ added, takeKeys, gone }`: how many renders were added, the takes whose
   * picture was rendered (a HUD's own video alone doesn't render its clips),
   * and how many takes were noted as deleted.
   */
  async function pickUpTakeFolderRenders() {
    const none = { added: 0, takeKeys: [], gone: 0 };
    const takeIndex = getTakeIndex();
    const takes = knownTakeFolders(takeIndex);
    if (takes.length === 0) return none;
    const started = io.now();
    const states = await io.fetchStates(takes.map((take) => take.folder));
    if (!states) {
      io.log(rendersPickUpFailedLine(takes.length));
      return none;
    }
    if (getTakeIndex() !== takeIndex) return none;
    let added = 0;
    const takeKeys = [];
    takes.forEach((take, i) => {
      const began = sessionBeganAt(takeIndex, take.takeKey);
      const history = (states[i]?.renders || []).filter((render) => canBeOfTake(render, began));
      const pictures = recordTakeFolderRenders(takeIndex, take.takeKey, history.filter((render) => !isHudRender(render)));
      if (pictures > 0) takeKeys.push(take.takeKey);
      added += pictures + recordTakeFolderRenders(takeIndex, take.takeKey, history.filter(isHudRender));
    });
    io.log(rendersPickedUpLine(takes.length, added, io.now() - started));
    const gone = noteGone(takes.filter((_take, i) => states[i]?.deleted).map((take) => take.takeKey));
    // The project now holds more than its file: saving keeps it.
    if (added > 0 || gone > 0) markDirty();
    return { added, takeKeys, gone };
  }

  return { startRecording, noteFinished, pickUpTakeFolderRenders };
}
