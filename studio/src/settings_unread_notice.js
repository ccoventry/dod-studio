// settings_unread_notice.js
// The toast at start-up when settings.json holds values this build can't read
// (a newer version's, or a damaged file's): they show their defaults and stay
// in the file until changed, which the log already said and a player who sees
// a setting reset never reads (#1623, #1580).

import { takeUnreadSettingsNotice } from './ipc_bridge.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

/** How long the toast stays: long enough to read a list of names. */
const UNREAD_TOAST_MS = 12000;
/** Settings the toast names before "and N more". */
const NAMED = 3;

/** The setting a JSON pointer into the settings file names: "/obs/quality"
 *  is "obs quality", "/render_codec" is "render codec". */
export function settingName(path) {
  return String(path).split('/').filter(Boolean).map((part) => part.replace(/_/g, ' ')).join(' ');
}

/** The toast line for the paths of values kept unread, or null for none. */
export function unreadSettingsLine(paths) {
  const list = Array.isArray(paths) ? paths : [];
  if (list.length === 0) return null;
  const names = list.map(settingName);
  const shown = names.slice(0, NAMED).join(', ');
  const rest = names.length - NAMED;
  return STRINGS.SETTINGS_UNREAD.toast(rest > 0 ? `${shown} and ${rest} more` : shown, list.length);
}

/** Asks once for the values kept unread and says so in a toast. */
export function startUnreadSettingsNotice() {
  takeUnreadSettingsNotice().then((paths) => {
    const line = unreadSettingsLine(paths);
    if (line) showToast(line, 'warning', UNREAD_TOAST_MS);
  });
}
