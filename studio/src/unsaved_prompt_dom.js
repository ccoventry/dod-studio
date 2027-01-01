// unsaved_prompt_dom.js
// Fills the unsaved-changes modal with the wording unsaved_target.js builds
// (#1747). The wording is pure; this is the one place that touches the page.

import { unsavedPromptWording, unsavedTargetLine } from './unsaved_target.js';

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
