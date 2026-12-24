// settings_unread_notice.js
// The toast at start-up when settings.json holds values this build can't read
// (a newer version's, or a damaged file's): they show their defaults and stay
// in the file until changed, which the log already said and a player who sees
// a setting reset never reads (#1623, #1580).

import { takeSettingsResetNotice, takeUnreadSettingsNotice } from './ipc_bridge.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

/** How long the toast stays: long enough to read a list of names. */
const UNREAD_TOAST_MS = 12000;
/** Settings the toast names before "and N more". */
const NAMED = 3;

/** The setting a JSON pointer into the settings file names: the label of
 *  its control when it has one, else its name in the file ("/some_key" is
 *  "some key"); "~1" and "~0" in a key are read as "/" and "~". */
export function settingName(path) {
  const parts = String(path).split('/').filter(Boolean).map((part) => part.replace(/~1/g, '/').replace(/~0/g, '~'));
  const label = STRINGS.SETTINGS_UNREAD.LABELS[parts.join('/')];
  return label || parts.map((part) => part.replace(/_/g, ' ')).join(' ');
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

/** Asks once for the values kept unread, and whether the whole file couldn't
 *  be read (#1820), and says so in a toast. */
export function startUnreadSettingsNotice() {
  takeUnreadSettingsNotice().then((paths) => {
    const line = unreadSettingsLine(paths);
    if (line) showToast(line, 'warning', UNREAD_TOAST_MS);
  }).catch((err) => console.error('Failed to show the unread settings notice:', err));
  takeSettingsResetNotice().then((reset) => {
    if (reset) showToast(STRINGS.SETTINGS_UNREAD.RESET_TOAST, 'warning', UNREAD_TOAST_MS);
  }).catch((err) => console.error('Failed to show the settings reset notice:', err));
}
