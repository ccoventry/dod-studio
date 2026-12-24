// watch_in_game_cell.js
// Highlight Details' Try column (#2113): the Watch in Game and Test Capture
// buttons of one row, and the event their click sends. watch_in_game.js takes
// it from there; detail_pane.js only places the cell.

import { STRINGS } from './strings.js';
import { escapeHtml } from './html.js';
import { TRY_EVENT, isTryBusy, tryButtonTitle } from './watch_in_game_logic.js';

/** The Try column's heading cell. */
export function tryHeaderHtml() {
  return `<th class="col-try" title="${escapeHtml(STRINGS.WATCH_IN_GAME.COL_TRY_TITLE)}">${STRINGS.WATCH_IN_GAME.COL_TRY}</th>`;
}

/** One row's Try cell: both buttons, disabled while a try runs. */
export function tryCellHtml() {
  const disabled = isTryBusy() ? 'disabled' : '';
  return `<td class="streak-try col-try">
        <button type="button" class="streak-try-btn streak-watch-btn" data-try="watch" ${disabled} title="${escapeHtml(tryButtonTitle('watch'))}">${STRINGS.WATCH_IN_GAME.WATCH_BUTTON}</button>
        <button type="button" class="streak-try-btn streak-test-capture-btn" data-try="test" ${disabled} title="${escapeHtml(tryButtonTitle('test'))}">${STRINGS.WATCH_IN_GAME.TEST_BUTTON}</button>
      </td>`;
}

/**
 * Wires the row's Try buttons: each hint is read again on hover or focus, as
 * the Capture tab may have changed, and a click sends `TRY_EVENT` with the
 * demo part and the highlight.
 */
export function wireTryButtons(tr, demo, streak) {
  tr.querySelectorAll('.streak-try-btn').forEach((btn) => {
    const retitle = () => { btn.title = tryButtonTitle(btn.dataset.try); };
    btn.addEventListener('mouseenter', retitle);
    btn.addEventListener('focus', retitle);
    btn.addEventListener('click', () => btn.dispatchEvent(new CustomEvent(TRY_EVENT, { bubbles: true, detail: { action: btn.dataset.try, demo, streak } })));
  });
}
