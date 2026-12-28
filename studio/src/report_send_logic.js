// report_send_logic.js — the rules of Help > Report a problem's Send to DoD
// Studio (#2147), with no DOM: what is asked of the backend and how its
// answers read. report_send.js draws them.

import { STRINGS } from './strings.js';
import { mbOrKbText } from './byte_size.js';
import { fileDateText } from './report_logic.js';

/** The largest report that can be sent, files and all. Mirrors
 *  `MAX_ENVELOPE_BYTES` in native/src/problem_report/envelope.rs
 *  (report_send_logic.test.js checks). */
export const MAX_SEND_BYTES = 10 * 1024 * 1024;

/** The digits of a report's ID the user sees and quotes. Mirrors
 *  `SHORT_ID_DIGITS` in envelope.rs (the same test checks). */
export const SHORT_ID_DIGITS = 8;

const SECS_PER_MINUTE = 60;
const MINUTES_PER_HOUR = 60;

/** A report's ID as it is shown. */
export function shortId(id) {
  return String(id || '').slice(0, SHORT_ID_DIGITS);
}

/** Whether a file can't go in a sent report whatever else does: a crash dump
 *  over the limit (dumps go as they are; the logs are compressed). */
export function neverFitsASentReport(file) {
  return file.kind === 'crash_dump' && file.size_bytes > MAX_SEND_BYTES;
}

/** The `prepare_report` request for what the dialog collected
 *  ({ reportText, kind, where, versions, crashId, paths }). A suggestion
 *  happened nowhere; versions that could not be read are sent as unknown. */
export function sendRequest({ reportText, kind, where, versions, crashId, paths }) {
  const unknown = STRINGS.REPORT.UNKNOWN_VERSION;
  const version = (name) => versions?.[name] || unknown;
  return {
    report_text: reportText,
    kind,
    place: kind === 'problem' ? where : null,
    versions: {
      studio: version('studio'),
      channel: version('channel'),
      engine: version('engine'),
      hlae: version('hlae'),
      windows: version('windows'),
    },
    crash_id: crashId || null,
    paths,
  };
}

/** How long the relay asks to wait, in words, or '' when it doesn't say. */
export function waitText(secs) {
  const R = STRINGS.REPORT;
  if (!(secs > 0)) return '';
  const minutes = Math.ceil(secs / SECS_PER_MINUTE);
  if (minutes <= MINUTES_PER_HOUR) return R.waitMinutes(minutes);
  return R.waitHours(Math.ceil(minutes / MINUTES_PER_HOUR));
}

/** What came of sending the report `id`, for the dialog: `outcome` is the
 *  backend's `{ status: 'sent' | 'not_yet' | 'refused' | 'no_longer_waiting',
 *  reason, wait_secs }`. `goneReport` is the waiting report's row when the
 *  form no longer holds it: refused, it is gone, so Save can't help. */
export function outcomeText(id, outcome, goneReport = null) {
  const R = STRINGS.REPORT;
  if (outcome.status === 'sent') return R.sent(shortId(id));
  if (outcome.status === 'refused') {
    return goneReport ? R.waitingRefused(fileDateText(goneReport.written_unix_secs), shortId(id)) : R.SEND_REFUSED;
  }
  if (outcome.status === 'no_longer_waiting') return R.NO_LONGER_WAITING;
  const why = {
    no_connection: R.NOT_SENT_NO_CONNECTION,
    broke_off: R.NOT_SENT_BROKE_OFF,
    too_many: R.NOT_SENT_TOO_MANY,
  }[outcome.reason] || R.NOT_SENT_UNAVAILABLE;
  return [why, waitText(outcome.wait_secs), R.NOT_SENT_KEPT].filter(Boolean).join(' ');
}

/** What a report that is ready holds, one line each: the text, the versions
 *  and the Discord name when there is one, which crash it is when Studio
 *  knows, then each file. */
export function readyLines(ready, discordName) {
  const R = STRINGS.REPORT;
  const crash = ready.crash ? [R.readyCrash(ready.crash)] : [];
  return [discordName ? R.READY_TEXT_AND_DISCORD : R.READY_TEXT, ...crash, ...ready.files];
}

/** The line about a crash dump that stays on this PC, or ''. */
export function leftOutText(ready) {
  const dump = ready.left_out;
  return dump ? STRINGS.REPORT.dumpLeftOut(dump.name, mbOrKbText(dump.size_bytes), mbOrKbText(MAX_SEND_BYTES)) : '';
}

/** A waiting report's row: its first line and when it was written. */
export function waitingText(report) {
  return STRINGS.REPORT.waitingRow(report.title, fileDateText(report.written_unix_secs));
}

/** The messages for what Studio's start did with the waiting reports
 *  ({ sent, refused, dropped }, each a list of reports): `[{ text, kind }]`.
 *  They name a report by its date and ID, never by the user's words: a
 *  message goes in the activity log, and that goes in later reports. */
export function startMessages({ sent = [], refused = [], dropped = [] }) {
  const R = STRINGS.REPORT;
  const date = (r) => fileDateText(r.written_unix_secs);
  return [
    ...sent.map((r) => ({ text: R.waitingSent(date(r), shortId(r.id)), kind: 'success' })),
    ...refused.map((r) => ({ text: R.waitingRefused(date(r), shortId(r.id)), kind: 'warning' })),
    ...dropped.map((r) => ({ text: R.waitingDropped(date(r), shortId(r.id)), kind: 'warning' })),
  ];
}
