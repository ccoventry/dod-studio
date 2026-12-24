// analyzer_demo_choice.js
// The Demo Analyzer opens one demo, so several demos selected in Explorer
// can't all go there (#2051, #1936). The decisions, free of the page: when
// to ask, how a list grows while the question is open, and what each answer
// does. The question itself is analyzer_demo_choice_dialog.js.

import { STRINGS } from './strings.js';

/** The setting's label and its Studio option as Settings shows them, so the
 *  question and its log lines follow a rename. */
export function demTargetNames() {
  const C = STRINGS.CAPTURE_CONFIG;
  return { setting: C.DEM_OPEN_TARGET_LABEL.replace(/:\s*$/, ''), queue: C.DEM_OPEN_TARGET_QUEUE };
}

/** Whether to ask which demo the Demo Analyzer should open: more than one
 *  demo, and Settings sends demos to the Analyzer (not the queue). */
export function needsAnalyzerChoice(demos, target) {
  return target !== 'queue' && demos.length > 1;
}

/** `list` with the paths of `more` it doesn't hold yet, in arrival order. */
export function joinDemoList(list, more) {
  const seen = new Set(list);
  return [...list, ...more.filter((p) => !seen.has(p) && seen.add(p))];
}

/**
 * What an answer does.
 * @param {{kind: 'pick', path: string}|{kind: 'studio'}|{kind: 'cancel'}} choice
 * @param {string[]} demos  The list as it stood when the answer came.
 * @returns {{action: 'analyzer', path: string}
 *   |{action: 'queue', demos: string[], setTarget: 'queue'}
 *   |{action: 'none'}}  `setTarget` is the "Open .dem Files In" value to save.
 */
export function resolveAnalyzerChoice(choice, demos) {
  if (choice?.kind === 'pick' && demos.includes(choice.path)) {
    return { action: 'analyzer', path: choice.path };
  }
  if (choice?.kind === 'studio') {
    return { action: 'queue', demos: [...demos], setTarget: 'queue' };
  }
  return { action: 'none' };
}
