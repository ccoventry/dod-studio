// project_vegas_export.js
// The "Export Project to VEGAS" button on the Render tab (#1264): an EDL of
// every video rendered for the loaded project that is still on disk, taken
// from the project's own record (take_renders.js), so a take that was deleted
// still has its videos in the movie. Moved videos are found again by name in
// the render export folders; missing ones are counted in the toast. A file that
// is another render's, which took the name since, is not put in for the old one.

import { writeTextFile, logFrontendEvent, locateRenderedVideos } from './ipc_bridge.js';
import { pickSaveFile } from './pick_path.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';
import { projectRenderedVideos, withoutTakenNames, videoToLocate, existingVideos } from './take_renders.js';
import { videosToExport, clipsOfVideos } from './project_vegas_logic.js';
import { vegasEdl, edlDefaultPath, EDL_SAVE_FILTER } from './vegas_edl.js';
import { probeLengths, saveManifest } from './vegas_edl_export.js';
import { nameplateCount } from './clip_manifest.js';
import { lengthsView, lookupView, pickingView, writingView, createVegasProgress } from './project_vegas_progress.js';
import { projectEdlStartLine, projectEdlExportedLine, projectEdlNotWrittenLine } from './project_log.js';

const defaultIo = {
  locate: locateRenderedVideos,
  probe: probeLengths,
  pickPath: (clips) => pickSaveFile({
    defaultPath: edlDefaultPath(clips),
    filters: [EDL_SAVE_FILTER, { name: 'All files', extensions: ['*'] }],
  }).catch((err) => {
    console.error('Save dialog failed:', err);
    return null;
  }),
  write: writeTextFile,
  saveManifest,
  log: logFrontendEvent,
  toast: showToast,
  progress: createVegasProgress(),
  now: () => Date.now(),
};

/**
 * @param {object} app  `getTakeIndex()`, `getAllDemos()` the project's;
 *   `ffmpegPath()` the FFmpeg override, if any. `io` swaps the disk, dialog,
 *   log and toasts out in tests.
 * @returns {{ run: () => Promise<boolean> }}  `run` resolves to whether an
 *   EDL was saved.
 */
export function createProjectVegasExport({
  getTakeIndex, getAllDemos, ffmpegPath = () => null, io = defaultIo,
}) {
  // The bar and its line stay up from the click until the run ends, however it ends.
  async function run() {
    try {
      return await exportProject();
    } finally {
      io.progress?.hide();
    }
  }

  async function exportProject() {
    const takeIndex = getTakeIndex() || {};
    const demos = getAllDemos() || [];
    const recorded = withoutTakenNames(projectRenderedVideos(takeIndex));
    if (recorded.length === 0) {
      io.toast(STRINGS.RENDER.exportProjectNone(0), 'info');
      return false;
    }
    const started = io.now();
    const { videos: chosen, scope } = videosToExport(recorded, demos);
    io.log(projectEdlStartLine(recorded.length, chosen.length, scope));
    io.progress?.show(lookupView(chosen.length));
    const located = await io.locate(chosen.map((video) => videoToLocate(video)));
    if (!located) {
      io.toast(STRINGS.RENDER.exportProjectLookFailed, 'error');
      io.log('[project] VEGAS export: the lookup for the rendered videos failed');
      return false;
    }
    const found = existingVideos(chosen, located);
    const missing = chosen.length - found.length;
    if (found.length === 0) {
      io.toast(STRINGS.RENDER.exportProjectNone(chosen.length), 'info');
      io.log(projectEdlNotWrittenLine('missing', chosen.length, scope, io.now() - started));
      return false;
    }
    io.progress?.show(lengthsView(0, found.length));
    const lengths = await io.probe(
      found.map((video) => video.output_path),
      ffmpegPath(),
      (done) => io.progress?.show(lengthsView(done, found.length)),
    );
    const { clips, skipped } = clipsOfVideos(found, takeIndex, lengths);
    if (clips.length === 0) {
      io.toast(STRINGS.RENDER.exportEdlNone(skipped), 'info');
      io.log(projectEdlNotWrittenLine('unreadable', chosen.length, scope, io.now() - started));
      return false;
    }
    io.progress?.show(pickingView());
    const path = await io.pickPath(clips);
    if (!path) {
      io.log(projectEdlNotWrittenLine('cancelled', chosen.length, scope, io.now() - started));
      return false;
    }
    io.progress?.show(writingView());
    try {
      await io.write(path, vegasEdl(clips));
    } catch (err) {
      io.toast(STRINGS.RENDER.exportEdlFailed(err), 'error');
      io.log(`[project] VEGAS export could not write ${path}: ${err}`);
      return false;
    }
    const manifest = await io.saveManifest(path, clips, { takeIndex, demos });
    io.log(projectEdlExportedLine(clips.length, scope, missing, skipped, io.now() - started));
    io.toast(STRINGS.RENDER.exportProjectDone(clips.length, scope, missing, skipped, nameplateCount(manifest)), 'success');
    return true;
  }
  return { run };
}

/** Wires the button; the factory's options are `createProjectVegasExport`'s. */
export function startProjectVegasExport(options) {
  const button = document.querySelector('#export-project-edl-btn');
  const exporter = createProjectVegasExport(options);
  button?.addEventListener('click', async () => {
    button.disabled = true;
    try {
      await exporter.run();
    } catch (err) {
      console.error('Project VEGAS export failed:', err);
      showToast(STRINGS.RENDER.exportEdlFailed(err), 'error');
    } finally {
      button.disabled = false;
    }
  });
}
