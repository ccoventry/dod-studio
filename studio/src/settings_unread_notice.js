// settings_unread_notice.js
// The toast at start-up when settings.json holds values this build can't read
// (a newer version's, or a damaged file's): they show their defaults and stay
// in the file until changed, which the log already said and a player who sees
// a setting reset never reads (#1623, #1580). Once per set of such settings, not
// at every start (#1706): someone back on an older version may leave a newer
// one's value there on purpose, for when they return to it.

import { takeSettingsResetNotice, unreadSettingsPaths } from './ipc_bridge.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

/** How long the toast stays: long enough to read a list of names. */
const UNREAD_TOAST_MS = 12000;
/** Settings the toast names before "and N more". */
const NAMED = 3;
/** The set of settings the toast last named, so it shows once for each. */
const TOLD_KEY = 'dodstudio.settingsUnread.told';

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

function readTold() {
  try { return localStorage.getItem(TOLD_KEY) || ''; } catch { return ''; }
}

function writeTold(told) {
  try { localStorage.setItem(TOLD_KEY, told); } catch { /* storage unavailable: said again next time */ }
}

/** Remembers these settings as the ones the toast has named, and returns
 *  whether they are news: some, and not the set it named last. A start with
 *  none forgets that set, so the same setting unread again later is news; one
 *  that couldn't ask (null) leaves it. */
function rememberUnreadSet(paths) {
  if (!paths) return false;
  const set = [...paths].sort().join('\n');
  if (set === readTold()) return false;
  writeTold(set);
  return set !== '';
}

/** Says in a toast which values were kept unread, when it hasn't yet, and
 *  whether the whole file couldn't be read (#1820). */
export function startUnreadSettingsNotice() {
  unreadSettingsPaths().then((paths) => {
    if (rememberUnreadSet(paths)) showToast(unreadSettingsLine(paths), 'warning', UNREAD_TOAST_MS);
  }).catch((err) => console.error('Failed to show the unread settings notice:', err));
  takeSettingsResetNotice().then((reset) => {
    if (reset) showToast(STRINGS.SETTINGS_UNREAD.RESET_TOAST, 'warning', UNREAD_TOAST_MS);
  }).catch((err) => console.error('Failed to show the settings reset notice:', err));
}
