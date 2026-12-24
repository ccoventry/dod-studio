// hints_notice.js
// The one-time toast after the update that renamed ds_hud_hide_hints to
// ds_hud_hide_mg_hint and made a demo's hint box follow _ah only with
// ds_hud_hints_follow_ah 1 (#1819). Every settings file from before that
// update gets it at start, so a capture run without opening the Commands tab
// isn't a surprise. When the start-up ask fails (the save that clears it
// failed), the first click on the Commands tab asks again.

import { takeHintsFollowAhNotice } from './ipc_bridge.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

/** A one-time notice worth reading: longer than a status toast. */
export const HINTS_NOTICE_TOAST_MS = 15000;

const COMMANDS_TAB = '.config-tab-btn[data-tab="tab-custom-commands"]';

/**
 * Asks once at start, and once more on the first Commands-tab click if the
 * start-up ask said nothing. Returns the start-up ask's promise.
 * @param {object} [deps]  take() resolves true when the notice is due (and
 *   clears it), toast(text, kind, ms) shows it, tab is the Commands tab button.
 */
export function startHintsNotice({
  take = takeHintsFollowAhNotice,
  toast = showToast,
  tab = document.querySelector(COMMANDS_TAB),
} = {}) {
  const say = (show) => {
    if (show) toast(STRINGS.CAPTURE_CONFIG.HINTS_FOLLOW_AH_NOTICE, 'info', HINTS_NOTICE_TOAST_MS);
    return show;
  };
  const failed = (err) => {
    console.error('Failed to show the hints notice:', err);
    return false;
  };
  return take().then(say).catch(failed).then((shown) => {
    if (!shown) tab?.addEventListener('click', () => take().then(say).catch(failed), { once: true });
    return shown;
  });
}
