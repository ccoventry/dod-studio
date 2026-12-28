// report_logic.js — the rules of Help > Report a problem (#934), with no
// DOM: which files are ticked for where it happened, the report's text, the
// GitHub new-issue address and the zip's default name. report_problem.js
// draws the dialog from these.

import { STRINGS } from './strings.js';
import { mbOrKbText } from './byte_size.js';

/** GitHub's new-issue page for this repo. */
export const ISSUE_NEW_URL = 'https://github.com/ccoventry/dod-studio/issues/new';

/** The longest new-issue address built. Browsers and GitHub take about 8 KB;
 *  the logs never go in it, only the text. */
export const MAX_ISSUE_URL_CHARS = 6000;

/** The issue title's longest length in characters (code points), from the
 *  description's first line. */
export const MAX_TITLE_CHARS = 80;

/** The report's own text inside the zip. Mirrors `REPORT_TEXT_NAME` in
 *  native/src/problem_report/bundle.rs (report_logic.test.js checks). */
export const REPORT_TEXT_NAME = 'report.txt';

/** The label each kind of report asks for. GitHub applies it only for
 *  people who may label issues; for others the page ignores it. */
const ISSUE_LABELS = { problem: 'bug', suggestion: 'enhancement' };

/** Which logs are ticked for where a problem happened. A suggestion ticks
 *  none (#934's table). */
const PRETICKED_KINDS = {
  studio: ['activity_log'],
  game: ['hook_log', 'activity_log', 'console_log'],
  capture: ['activity_log', 'hook_log', 'console_log'],
};

/** The ID of the crash a report is about, or null. `crash` is what the crash
 *  prompt opened the dialog with ({ id, text }); once the line that names the
 *  crash is gone from `description`, the report is about something else. */
export function crashIdFor(crash, description) {
  const line = String(crash?.text || '').split('\n')[0];
  return line && String(description || '').includes(line) ? crash.id : null;
}

/** The files the dialog lists for `kind`: a crash dump only on a problem. */
export function visibleFiles(files, kind) {
  return (files || []).filter((f) => kind === 'problem' || f.kind !== 'crash_dump');
}

/** The paths ticked for `kind` and `where`. A crash dump is never ticked by
 *  itself: it is large and holds the program's memory. */
export function pretickedPaths(files, { kind, where }) {
  if (kind !== 'problem') return [];
  const kinds = PRETICKED_KINDS[where] || [];
  return visibleFiles(files, kind).filter((f) => kinds.includes(f.kind)).map((f) => f.path);
}

/** Whether a report can be saved: only once something is written. */
export function canSave(description) {
  return String(description || '').trim().length > 0;
}

/** The issue's title: the description's first line, cut to
 *  MAX_TITLE_CHARS by whole characters, so an emoji is never split into a
 *  lone surrogate (which encodeURIComponent refuses). */
export function issueTitle(description) {
  const first = String(description || '').split('\n').map((l) => l.trim()).find(Boolean) || '';
  const chars = Array.from(first);
  return chars.length > MAX_TITLE_CHARS ? `${chars.slice(0, MAX_TITLE_CHARS - 1).join('').trimEnd()}…` : first;
}

function whereText(where) {
  const R = STRINGS.REPORT;
  return { studio: R.TEXT_WHERE_STUDIO, game: R.TEXT_WHERE_GAME, capture: R.TEXT_WHERE_CAPTURE }[where] || where;
}

/** The kind, where and versions lines that follow the description. */
function detailLines({ kind, where, versions }) {
  const R = STRINGS.REPORT;
  const v = versions || {};
  const unknown = R.UNKNOWN_VERSION;
  const lines = [R.textKind(kind === 'problem' ? R.TEXT_KIND_PROBLEM : R.TEXT_KIND_SUGGESTION)];
  if (kind === 'problem') lines.push(R.textWhere(whereText(where)));
  lines.push(
    '',
    `${R.TEXT_VERSIONS}:`,
    R.textStudio(v.studio || unknown, v.channel || unknown),
    R.textEngine(v.engine || unknown),
    R.textHlae(v.hlae || unknown),
    R.textWindows(v.windows || unknown),
  );
  return lines;
}

/** One attached file's line: its name and size, or how much of it goes in
 *  when it is cut to its end. */
function fileLine(file) {
  const R = STRINGS.REPORT;
  return file.kept_bytes ? R.textFileCut(file.name, mbOrKbText(file.kept_bytes)) : R.textFile(file.name, mbOrKbText(file.size_bytes));
}

/** The lines naming ticked files that were gone when the report was
 *  saved, or none. */
function missingLines(missing) {
  const R = STRINGS.REPORT;
  return (missing || []).length ? ['', `${R.TEXT_MISSING}:`, ...missing.map((name) => R.textMissing(name))] : [];
}

/**
 * The whole report as text: report.txt in the zip and what is copied for
 * sending without GitHub. `files` are the ticked ones still there when it
 * is saved; `missing` names the ticked ones that were gone. `discordName` is
 * given only for a report sent to DoD Studio.
 */
export function reportText({ kind, where, description, versions, files, missing, discordName }) {
  const R = STRINGS.REPORT;
  const attached = (files || []).length ? files.map(fileLine) : [R.TEXT_NO_FILES];
  return [
    String(description || '').trim(),
    '',
    '---',
    ...detailLines({ kind, where, versions }),
    ...(discordName ? [R.textDiscord(discordName)] : []),
    '',
    `${R.TEXT_FILES}:`,
    ...attached,
    ...missingLines(missing),
    '',
  ].join('\n');
}

/** The issue body for `description`: it, the details, and where the logs
 *  are. `cut` adds the line saying the text was cut. */
function issueBody({ kind, where, versions }, description, cut) {
  const R = STRINGS.REPORT;
  return [description, ...(cut ? ['', R.textCut(REPORT_TEXT_NAME)] : []), '', '---', ...detailLines({ kind, where, versions }), '', R.TEXT_ZIP_HINT].join('\n');
}

function issueAddress(title, body, kind) {
  // encodeURIComponent, not URLSearchParams: a space as %20 reads the same
  // everywhere, where URLSearchParams' `+` relies on the page decoding it.
  const query = [['title', title], ['body', body], ['labels', ISSUE_LABELS[kind] || '']]
    .map(([key, value]) => `${key}=${encodeURIComponent(value)}`)
    .join('&');
  return `${ISSUE_NEW_URL}?${query}`;
}

/**
 * GitHub's new-issue address with the title, the text and the label filled
 * in, never the logs. A description too long for MAX_ISSUE_URL_CHARS is cut
 * at a whole character, and the body says the whole text is in the zip.
 */
export function issueUrl({ kind, where, description, versions }) {
  const text = String(description || '').trim();
  const title = issueTitle(text);
  const whole = issueAddress(title, issueBody({ kind, where, versions }, text, false), kind);
  if (whole.length <= MAX_ISSUE_URL_CHARS) return whole;
  const chars = Array.from(text);
  let low = 0;
  let high = chars.length;
  // The longest start of the text that still fits.
  while (low < high) {
    const mid = Math.ceil((low + high) / 2);
    const url = issueAddress(title, issueBody({ kind, where, versions }, `${chars.slice(0, mid).join('')}…`, true), kind);
    if (url.length <= MAX_ISSUE_URL_CHARS) low = mid;
    else high = mid - 1;
  }
  return issueAddress(title, issueBody({ kind, where, versions }, `${chars.slice(0, low).join('')}…`, true), kind);
}

/** The zip's default name, `dodstudio-report-20261130-0412.zip`, from the
 *  local time `now`. */
export function defaultReportName(now = new Date()) {
  const two = (n) => String(n).padStart(2, '0');
  const date = `${now.getFullYear()}${two(now.getMonth() + 1)}${two(now.getDate())}`;
  return `dodstudio-report-${date}-${two(now.getHours())}${two(now.getMinutes())}.zip`;
}

/** The zip's default path: `name` on the Desktop, or the name alone (the
 *  dialog's own folder) when the Desktop is unknown. */
export function defaultReportPath(desktopDir, name) {
  if (!desktopDir) return name;
  const sep = desktopDir.includes('\\') ? '\\' : '/';
  return `${desktopDir.replace(/[\\/]+$/, '')}${sep}${name}`;
}

/** A crash dump's date for its row, `2026-11-28 02:49` in local time,
 *  from its modified time in seconds; '' when unknown. */
export function fileDateText(unixSecs) {
  const secs = Number(unixSecs) || 0;
  if (secs <= 0) return '';
  const d = new Date(secs * 1000);
  const two = (n) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())} ${two(d.getHours())}:${two(d.getMinutes())}`;
}

/** GitHub's limit on an attached file. */
export const GITHUB_ATTACHMENT_LIMIT_BYTES = 25 * 1024 * 1024;

/** Whether a saved zip is over GitHub's attachment limit. */
export function tooBigForGitHub(zipBytes) {
  return (Number(zipBytes) || 0) > GITHUB_ATTACHMENT_LIMIT_BYTES;
}

/** Whether two snapshots of the dialog's form ({ description, kind, where,
 *  ticked, discordName }) hold the same report: the text, both picks, the
 *  Discord name and the same ticked files in any order. Start a new report shows only while the form
 *  is what the last zip holds (#1621). */
export function sameReportForm(a, b) {
  if (!a || !b) return false;
  const ticks = (f) => [...(f.ticked || [])].sort().join('\n');
  return a.description === b.description && (a.discordName || '') === (b.discordName || '') && a.kind === b.kind && a.where === b.where && ticks(a) === ticks(b);
}
