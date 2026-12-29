// queue_counts.js
// The Master Demo Queue's two count columns: Status (Pending / Captured /
// Rendered) and Review (unmarked / Keep / Maybe / Skip). Each is one cell of
// numbers separated by slashes, every number in its own colour, so five
// columns' worth of counts fit in two. The header carries a matching legend
// (the same letters in the same colours), and each cell's tooltip spells the
// numbers out in words.

import { HIGHLIGHT_STATUS, STATUS_COLORS, statusCountColor, REVIEW_COLORS, reviewCountColor } from './status_colors.js';
import { CURATION } from './take_index.js';
import { withCommas } from './number_text.js';
import { STRINGS } from './strings.js';

/** A highlight's status as the queue counts it: unset counts as None. */
const statusOf = (s) => s.status || HIGHLIGHT_STATUS.NONE;

/** The Status column's parts, in display order. */
export function statusCounts(streaks) {
  const list = streaks || [];
  return [HIGHLIGHT_STATUS.PENDING, HIGHLIGHT_STATUS.CAPTURED, HIGHLIGHT_STATUS.RENDERED].map((status) => {
    const count = list.filter((s) => statusOf(s) === status).length;
    return { key: status, count, color: statusCountColor(status, count), label: STRINGS.WORKSPACE.COUNT_LABELS[status] };
  });
}

/** The Review column's parts, in display order: unmarked first.
 *  `isRepeat(streak)` marks the highlights another copy of their recording
 *  holds (#1584): Review leaves them out, so they aren't counted unmarked.
 *  `markOf(streak)` is the mark Review reads (its own, or one shown from
 *  another copy). */
export function reviewCounts(streaks, isRepeat = () => false, markOf = (s) => s.curation) {
  const list = streaks || [];
  return [null, CURATION.KEEP, CURATION.MAYBE, CURATION.SKIP].map((mark) => {
    const count = list.filter((s) => (markOf(s) || null) === mark && (mark || !isRepeat(s))).length;
    const key = mark || 'Unmarked';
    return { key, count, color: reviewCountColor(key, count), label: STRINGS.WORKSPACE.COUNT_LABELS[key] };
  });
}

/** "2 Pending, 5 Captured, 0 Rendered": a count cell's tooltip. `say` writes a number. */
export function countsTitle(parts, say = String) {
  return parts.map((p) => `${say(p.count)} ${p.label}`).join(', ');
}

/** Spans for `parts`, each number in its colour, joined by grey slashes. */
function fillCounts(el, parts, text) {
  parts.forEach((p, i) => {
    if (i > 0) {
      const slash = document.createElement('span');
      slash.className = 'count-slash';
      slash.textContent = ' / ';
      el.appendChild(slash);
    }
    const span = document.createElement('span');
    span.style.color = p.color;
    span.textContent = text(p);
    el.appendChild(span);
  });
}

/** One count cell, e.g. 2 / 5 / 0, with its tooltip. */
export function countsCell(parts) {
  const td = document.createElement('td');
  td.className = 'queue-counts-cell';
  td.title = countsTitle(parts);
  fillCounts(td, parts, (p) => `${p.count}`);
  return td;
}

/** The same counts outside the table (the new look's cards), as a span that says them in
 *  words to a screen reader too. `label` names the column; `letters` puts each part's
 *  letter before its number, for where no header explains them. */
export function countsSpan(parts, { label, letters = false }) {
  const span = document.createElement('span');
  span.title = `${label}: ${countsTitle(parts, withCommas)}`;
  span.setAttribute('role', 'img');
  span.setAttribute('aria-label', span.title);
  fillCounts(span, parts, (p) => `${letters ? `${STRINGS.WORKSPACE.COUNT_LETTERS[p.key]} ` : ''}${withCommas(p.count)}`);
  return span;
}

/** Which statuses the highlights have, "C 1 / R 1", as a list of one span; empty for none. */
export function statusSpans(status) {
  const some = status.filter((part) => part.count > 0);
  return some.length ? [countsSpan(some, { label: STRINGS.WORKSPACE.TABLE_HEADER_STATUS, letters: true })] : [];
}

/**
 * Fills a header's legend (`.count-legend` inside the th) with the parts'
 * short letters in their colours, never greyed: P / C / R, – / K / M / S.
 */
function fillLegend(el, parts) {
  if (!el) return;
  el.textContent = '';
  const full = parts.map((p) => ({ ...p, color: p.key in STATUS_COLORS ? STATUS_COLORS[p.key] : REVIEW_COLORS[p.key] }));
  fillCounts(el, full, (p) => STRINGS.WORKSPACE.COUNT_LETTERS[p.key]);
}

/** Draws both headers' legends; called once at start-up. */
export function initCountLegends() {
  fillLegend(document.querySelector('#status-count-legend'), statusCounts([]));
  fillLegend(document.querySelector('#review-count-legend'), reviewCounts([]));
}
