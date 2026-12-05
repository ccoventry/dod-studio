// The wording of every "save before ...?" prompt (#1747): the question and
// buttons for what the prompt guards (closing Studio, or replacing the open
// session), and the line under the question saying what Save would do, which
// project file it writes, or that there is none yet. One builder so closing,
// opening, a new session and rescan, and Clear All's prompt, all say it the
// same way.
import { STRINGS } from './strings.js';
import { fileNameOf } from './path_display.js';

/**
 * @param {string|null|undefined} projectPath  The loaded project file, if any.
 * @param {{ needsCopy?: boolean }} [options]  `needsCopy`: the loaded project
 *   was saved by a newer build that asks older ones not to save over it, so
 *   Save makes a copy instead.
 * @returns {string}
 */
export function unsavedTargetLine(projectPath, { needsCopy = false } = {}) {
  const S = STRINGS.UNSAVED_CHANGES_MODAL;
  const name = projectPath ? (fileNameOf(projectPath) || projectPath) : '';
  if (!name) return S.TARGET_NONE;
  return needsCopy ? S.TARGET_COPY(name) : S.TARGET_LOADED(name);
}

/** The prompt's question and button labels: Close wording only when the
 *  prompt guards closing Studio; "Save" / "Don't Save" for anything else. */
export function unsavedPromptWording(closing) {
  const S = STRINGS.UNSAVED_CHANGES_MODAL;
  return closing
    ? { message: S.MESSAGE, save: S.SAVE_BUTTON, discard: S.DISCARD_BUTTON }
    : { message: S.MESSAGE_OTHER, save: S.SAVE_BUTTON_OTHER, discard: S.DISCARD_BUTTON_OTHER };
}

/** Writes the wording and the target line into the unsaved-changes modal's
 *  elements (the ones that are there: a harness may carry only some). */
export function fillUnsavedPrompt({ closing, projectPath, needsCopy }) {
  const wording = unsavedPromptWording(closing);
  const set = (selector, text) => { const el = document.querySelector(selector); if (el) el.textContent = text; };
  set('#unsaved-changes-summary', wording.message);
  set('#unsaved-changes-save-btn', wording.save);
  set('#unsaved-changes-discard-btn', wording.discard);
  set('#unsaved-changes-target', unsavedTargetLine(projectPath, { needsCopy }));
}
