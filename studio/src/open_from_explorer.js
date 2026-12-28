// open_from_explorer.js
// Wires the files Windows hands Studio (#528) once startup is done: the
// Settings → Pipeline controls for `.dem` Open With, why this window opened
// beside another one (opened_beside.js), then launch_files.js, which opens a
// double-clicked project or demo. Kept out of main.js, which
// only wires (#683).

import { openAnalyzerDemo } from './analyzer_pane.js';
import { createLaunchFiles } from './launch_files.js';
import { tellOpenedBeside } from './opened_beside.js';
import { initFileTypeSettings, getDemOpenTarget, applyDemOpenTarget } from './file_types_settings.js';

/**
 * @param {object} app  openProject(path) from project_session.js,
 *   addDemosToQueue(paths) and isScanning() from queue_scan.js, persist()
 *   saves the settings file.
 */
export function startOpenFromExplorer({ openProject, addDemosToQueue, isScanning, persist }) {
  initFileTypeSettings({ onSettingsChange: persist });
  tellOpenedBeside();
  return createLaunchFiles({
    openProject,
    openDemoInAnalyzer: openAnalyzerDemo,
    addDemosToQueue,
    getDemTarget: getDemOpenTarget,
    // "Open all in Studio instead" makes Studio the setting for next time.
    setDemTarget: (target) => { applyDemOpenTarget(target); persist(); },
    isScanning,
  }).start();
}
