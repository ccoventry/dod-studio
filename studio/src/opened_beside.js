// opened_beside.js
// Why there are two DoD Studio windows (#2080): a file opened from Explorer
// goes to the window already open, but one that is closing, frozen or running
// as administrator doesn't take it, and the file opens in a window of its own.
// That window says so.

import { takeOpenedBeside } from './ipc_bridge.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

/** Says once, in a toast that stays until it is closed, that this window
 *  opened because another one didn't take its file. `take` and `toast` are
 *  swappable for tests. */
export async function tellOpenedBeside({ take = takeOpenedBeside, toast = showToast } = {}) {
  if (await take() !== true) return;
  toast(STRINGS.OPENED_BESIDE, 'warning', 0, { sticky: true });
}
