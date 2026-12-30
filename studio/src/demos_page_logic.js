// demos_page_logic.js
// What the new look's Demos list says about its demos, with no DOM (demo_card.js
// and demos_tick_bar.js draw it).

import { countsTitle } from './queue_counts.js';
import { withCommas } from './number_text.js';
import { fileNameOf } from './path_display.js';
import { STRINGS } from './strings.js';

const S = STRINGS.DEMOS_PAGE;

/** How long `demos` play together, in seconds, or null while one's length isn't
 *  known: a demo whose file lost its frame count. */
export function lengthSecs(demos) {
  const each = demos.map((d) => (d.playback_frames > 0 && d.tickrate > 0 ? d.playback_frames / d.tickrate : null));
  return each.length && !each.includes(null) ? each.reduce((sum, secs) => sum + secs, 0) : null;
}

/** What a card says of who recorded `demo`: `recorder` is master_pane.js's
 *  `{ id, name }`, or null. Group by Player names the ones with none the same way. */
export function recorderText(demo, recorder) {
  if (recorder) return String(recorder.name || '').trim() || recorder.id;
  return demo.is_pov === false ? S.HLTV_DEMO : STRINGS.WORKSPACE.GROUP_NO_RECORDER;
}

/** How many of `total` demos are ticked, and how many of those aren't `shown`, by path. */
export function tickText({ ticked, shown, total }) {
  const visible = new Set(shown);
  return S.ticked(ticked.length, total, ticked.filter((path) => !visible.has(path)).length);
}

/** The shown demos' `totals`, of `total` queued, in words. */
export const totalsText = ({ totals, total }) => `${S.shownDemos(totals.demos, total)} · ${S.highlights(totals.highlights)}`;

/** What a card's number of highlights says when it is pointed at: which statuses they
 *  have, how many are ticked for capture, and why Clear keeps the demo. */
export function workTitle({ totals, reasons }) {
  const some = totals.status.filter((part) => part.count > 0);
  return [
    some.length && S.statusTitle(countsTitle(some, withCommas)),
    totals.selected && S.ticksForCapture(totals.selected),
    reasons.length && S.workTitle(reasons),
  ].filter(Boolean).join('\n');
}

/** What a card says of the better copy there is of its demo, `found` being betterOf's
 *  answer (copy_switch.js): `{ text, title }`. */
export function betterCopyText({ outside, better }) {
  const B = STRINGS.BETTER_COPY;
  const scanned = !outside || !!better.scan;
  const onThisPc = scanned ? B.CARD_OUTSIDE : B.CARD_UNSCANNED;
  const where = better.driveGone ? B.CARD_DRIVE_GONE : onThisPc;
  return { text: outside ? where : B.CARD, title: B.cardTitle(fileNameOf(better.path), scanned) };
}
