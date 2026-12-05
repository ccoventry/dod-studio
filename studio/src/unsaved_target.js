// The line every "save before ...?" prompt shows under its question: which
// project file Save would write, or that there is none yet (#1747). One
// builder so closing, opening, a new session, convert and rescan all say it
// the same way.
import { STRINGS } from './strings.js';
import { fileNameOf } from './path_display.js';

/**
 * @param {string|null|undefined} projectPath  The loaded project file, if any.
 * @returns {string}
 */
export function unsavedTargetLine(projectPath) {
  const S = STRINGS.UNSAVED_CHANGES_MODAL;
  const name = projectPath ? (fileNameOf(projectPath) || projectPath) : '';
  return name ? S.TARGET_LOADED(name) : S.TARGET_NONE;
}
