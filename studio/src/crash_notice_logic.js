// crash_notice_logic.js — the words of the crash prompt (crash_notice.js):
// which crash to ask about, how its toast reads, and the report it opens.
// No DOM, so Vitest reaches it.

import { STRINGS } from './strings.js';
import { fileDateText } from './report_logic.js';

/** "The game" or "DoD Studio", for a notice's `source`. */
export function crashWhat(notice) {
  const R = STRINGS.REPORT;
  return notice?.source === 'studio' ? R.CRASH_WHAT_STUDIO : R.CRASH_WHAT_GAME;
}

/** When a crash happened: the clock time for one today, the date and time
 *  for an older one. `now` is a Date. */
export function crashTimeText(unixSecs, now) {
  const at = new Date((Number(unixSecs) || 0) * 1000);
  const sameDay = at.getFullYear() === now.getFullYear()
    && at.getMonth() === now.getMonth()
    && at.getDate() === now.getDate();
  if (!sameDay) return fileDateText(unixSecs);
  return at.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
}

/** The crash to ask about: the newest pending one, or null. */
export function newestCrash(pending) {
  const list = Array.isArray(pending) ? pending : [];
  return list.reduce((newest, n) => (!newest || n.at_unix_secs > newest.at_unix_secs ? n : newest), null);
}

/** The toast's text for `pending` (the newest named, the rest counted). */
export function crashToastText(pending, now) {
  const R = STRINGS.REPORT;
  const newest = newestCrash(pending);
  if (!newest) return '';
  const others = pending.length - 1;
  return R.crashToast(crashWhat(newest), crashTimeText(newest.at_unix_secs, now), others > 0 ? R.crashMore(others) : '');
}

/** What Review fills the report with: which crash it is about, where it
 *  happened and the start of its description, which the user finishes. */
export function crashReportForm(notice, now) {
  const R = STRINGS.REPORT;
  return {
    crashId: notice?.id || null,
    where: notice?.source === 'studio' ? 'studio' : 'game',
    description: R.crashDescription(crashWhat(notice), crashTimeText(notice?.at_unix_secs, now), notice?.detail || ''),
  };
}
