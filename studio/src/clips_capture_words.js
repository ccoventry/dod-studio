// clips_capture_words.js
// What the end of the line under the new look's clip list says of the capture settings,
// with no DOM (clips_capture_line.js draws it).

import { summaryParts } from './capture_summary.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;
const C = STRINGS.CAPTURE_SUMMARY;

/** A setting's label without what its brackets add: `ProRes 422 (2/3 the size of HQ)`. */
export const withoutBrackets = (label) => label.replace(/\s*\(.*\)$/, '');

/** What `setup` (capture_pane.js's) captures: `1920×1080 at 120 fps`. */
export function captureWith(setup) {
  if (setup.mode === 'agr') return S.captureAgr(setup.agrFps);
  return setup.mode === 'obs' ? S.captureSizeObs(setup) : S.captureSize(setup);
}

function finishWords({ mode, finish }) {
  if (mode === 'agr' || !finish?.enabled || finish.needs || !finish.codecLabel) return '';
  return finish.codecLabel === C.FINISH_KEEP ? S.KEPT_AS_CAPTURED : S.finishedAs(withoutBrackets(finish.codecLabel));
}

/** Named only when there are some: most batches run none. */
function commandWords({ commandProfile, scheduledCount }) {
  const what = [commandProfile?.name && S.commandsOf(commandProfile.name), scheduledCount > 0 && C.scheduled(scheduledCount)].filter(Boolean);
  return what.length ? S.withCommands(what.join(' and ')) : '';
}

/**
 * What the line says of `setup` (capture_pane.js's): `{ text, title, problems }`, where
 * `problems` are the parts of today's summary that need something, each
 * `{ text, tab, field, blocking }`.
 */
export function captureLine(setup) {
  const parts = summaryParts(setup);
  return {
    text: `${S.captures(captureWith(setup))}${finishWords(setup)}${commandWords(setup)}.`,
    title: parts.map((part) => part.text).join(' · '),
    problems: parts.filter((part) => part.blocking || (part.key === 'finish' && setup.finish?.needs)),
  };
}
