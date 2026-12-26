// watch_in_game_cell.js
// The Watch in Game and Test Capture buttons on a highlight's card in
// Highlight Details (#2113), and the event their click sends. watch_in_game.js
// takes it from there; highlight_card.js only places them.

import { STRINGS } from './strings.js';
import { escapeHtml } from './html.js';
import { TRY_EVENT, isTryBusy, tryButtonTitle } from './watch_in_game_logic.js';

/** One highlight's two Try buttons, disabled while a try runs. */
export function tryButtonsHtml() {
  const disabled = isTryBusy() ? 'disabled' : '';
  return `<button type="button" class="streak-try-btn streak-watch-btn" data-try="watch" ${disabled} title="${escapeHtml(tryButtonTitle('watch'))}">${STRINGS.WATCH_IN_GAME.WATCH_BUTTON}</button>
      <button type="button" class="streak-try-btn streak-test-capture-btn" data-try="test" ${disabled} title="${escapeHtml(tryButtonTitle('test'))}">${STRINGS.WATCH_IN_GAME.TEST_BUTTON}</button>`;
}

/**
 * Wires a card's Try buttons: each hint is read again on hover or focus, as
 * the Capture tab may have changed, and a click sends `TRY_EVENT` with the
 * demo part and the highlight.
 */
export function wireTryButtons(card, demo, streak) {
  card.querySelectorAll('.streak-try-btn').forEach((btn) => {
    const retitle = () => { btn.title = tryButtonTitle(btn.dataset.try); };
    btn.addEventListener('mouseenter', retitle);
    btn.addEventListener('focus', retitle);
    btn.addEventListener('click', () => btn.dispatchEvent(new CustomEvent(TRY_EVENT, { bubbles: true, detail: { action: btn.dataset.try, demo, streak } })));
  });
}
