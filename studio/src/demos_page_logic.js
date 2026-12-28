// demos_page_logic.js
// What the new look's Demos list says about its demos, with no DOM (demo_card.js,
// demos_tick_bar.js and demos_page.js draw it).

import { countsTitle } from './queue_counts.js';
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

/**
 * The words on a card's bottom line, `[{ kind, text, title }]`, from its
 * highlights' `totals` (queue_totals.js), its `clips` in the project and the
 * `reasons` it holds work (master_pane.js). The counts today's columns showed one
 * by one are in the titles.
 */
export function cardWords({ totals, clips, reasons }) {
  const unmarked = totals.review[0].count;
  // Neither is left when every highlight is another copy's, which that copy's card counts.
  const marked = totals.review.slice(1).some((mark) => mark.count > 0);
  const words = [{ kind: 'count', text: S.highlights(totals.highlights) }];
  if (unmarked || marked) {
    words.push({ kind: 'count', text: unmarked ? S.toReview(unmarked) : S.REVIEWED, title: countsTitle(totals.review) });
  }
  if (clips || reasons.length) {
    words.push({
      kind: 'project',
      text: clips ? S.inProject(clips) : S.HAS_WORK,
      title: [countsTitle(totals.status), reasons.length ? S.workTitle(reasons) : ''].filter(Boolean).join('\n'),
    });
  }
  if (totals.selected) words.push({ kind: 'capture', text: S.forCapture(totals.selected), title: S.FOR_CAPTURE_TITLE });
  return words;
}

/** The tick bar's words for the `ticked` and `shown` paths of `total` demos. */
export function tickText({ ticked, shown, total }) {
  if (!ticked.length) return S.TICK_HINT;
  const visible = new Set(shown);
  return S.ticked(ticked.length, total, ticked.filter((path) => !visible.has(path)).length);
}

/** The line under the list for the shown demos' `totals`, of `total` queued. */
export function footText({ totals, total, clips }) {
  return {
    text: S.totals(S.shownDemos(totals.demos, total), totals.highlights, clips),
    title: S.totalsTitle(countsTitle(totals.status), countsTitle(totals.review), totals.selected),
  };
}
