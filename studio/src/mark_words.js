// mark_words.js
// The Review mark as the new look shows it (highlight_line.js, clip_details.js): Keep, Maybe
// and Skip as three words, one press each, and a press on the chosen one clears it.

import { button, el } from './shell_nodes.js';
import { REVIEW_COLORS } from './status_colors.js';
import { CURATION } from './take_index.js';
import { STRINGS } from './strings.js';

const H = STRINGS.HIGHLIGHTS;

const WORDS = [
  [CURATION.KEEP, H.CURATION_KEEP],
  [CURATION.MAYBE, H.CURATION_MAYBE],
  [CURATION.SKIP, H.CURATION_SKIP],
];

/**
 * @param {object} app  label, which says whose marks they are; markOf() the highlight's
 *   mark now, onPick(mark) the one pressed, '' to clear it.
 * @returns {{ node: HTMLElement, refresh: () => void }}  refresh() after the mark changed;
 *   the words stay the same buttons, so the one pressed keeps the focus.
 */
export function createMarkWords({ label, markOf, onPick }) {
  const node = el('span', 'highlights-marks');
  node.setAttribute('role', 'group');
  node.setAttribute('aria-label', label);
  node.title = STRINGS.HIGHLIGHTS_SIDE.MARKS_TITLE;
  const words = WORDS.map(([mark, text]) => {
    // A double click is one press: its second click would clear what its first chose.
    const onClick = (e) => { if (e.detail < 2) onPick(markOf() === mark ? '' : mark); };
    const word = button('highlights-mark', text, { onClick });
    word.dataset.mark = mark;
    node.append(word);
    return { mark, word };
  });
  const refresh = () => words.forEach(({ mark, word }) => {
    const chosen = markOf() === mark;
    word.setAttribute('aria-pressed', String(chosen));
    word.style.color = chosen ? REVIEW_COLORS[mark] : '';
  });
  refresh();
  return { node, refresh };
}
