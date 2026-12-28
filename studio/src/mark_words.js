// mark_words.js
// The Review mark as the new look shows it (highlights_side.js): Keep, Maybe and Skip
// as three words on the card, one press each, and a press on the chosen one clears it.
// Each press sets today's Review box, which stays in the card unseen, so what a mark
// does is still detail_pane.js's.

import { button, el } from './shell_nodes.js';
import { REVIEW_COLORS } from './status_colors.js';
import { STRINGS } from './strings.js';

/** One card's three words, in place of its Review `box`; `press(value)` sets the mark. */
function wordsFor(box, press) {
  const words = el('span', 'highlights-marks');
  words.setAttribute('role', 'group');
  words.setAttribute('aria-label', STRINGS.HIGHLIGHTS.REVIEW_LABEL);
  words.title = STRINGS.HIGHLIGHTS_SIDE.MARKS_TITLE;
  for (const { value, text } of [...box.options].filter((option) => option.value)) {
    const chosen = box.value === value;
    // A double click is one press: its second click would clear what its first chose.
    const onClick = (e) => { if (e.detail < 2) press(value, chosen ? '' : value); };
    const word = button('highlights-mark', text, { onClick });
    word.dataset.mark = value;
    word.setAttribute('aria-pressed', String(chosen));
    if (chosen) word.style.color = REVIEW_COLORS[value];
    words.append(word);
  }
  return words;
}

/** Puts the words on every card in `container`. Run after each draw of the cards. */
export function drawMarkWords(container) {
  container.querySelectorAll('.highlight-card').forEach((card, n) => {
    const box = card.querySelector('.streak-curation-select');
    box.hidden = true;
    box.after(wordsFor(box, (word, mark) => {
      box.value = mark;
      box.dispatchEvent(new Event('change'));
      // That drew the cards again, in the same order, so the word pressed is a new one.
      container.querySelectorAll('.highlight-card')[n]?.querySelector(`[data-mark="${word}"]`)?.focus({ preventScroll: true });
    }));
  });
}
