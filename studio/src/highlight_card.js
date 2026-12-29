// highlight_card.js
// One highlight as a card in Highlight Details, laid out as the UI facelift
// draws it: the kill count as a badge, time, length and player beside it, the
// weapons under them, the actions on the right, and the highlight's tags
// (highlight_tags.js) along the bottom. HTML only: detail_pane.js works out
// the values and wires the controls.

import { STRINGS } from './strings.js';
import { placesNow } from './place_names.js';
import { escapeHtml } from './html.js';
import { changedSinceCapture } from './captured_range.js';
import { CURATION, isRangeModified } from './take_index.js';
import { REVIEW_COLORS, statusColor } from './status_colors.js';
import { highlightTagsHtml } from './highlight_tags.js';
import { tryButtonsHtml } from './watch_in_game_cell.js';

/** The tick box and the highlight's number in the list. */
function pickHtml({ rowNum, streakIdx, streak, skipped, tickTitle }) {
  const H = STRINGS.HIGHLIGHTS;
  const title = skipped ? H.SKIPPED_CB_TITLE : (tickTitle || H.ROW_CHECK_TITLE);
  return `<div class="highlight-pick">
      <input type="checkbox" class="streak-select-cb" data-index="${streakIdx}" aria-label="${H.rowCheckLabel(rowNum)}" title="${escapeHtml(title)}" ${streak.selected ? 'checked' : ''} ${skipped ? 'disabled' : ''} />
      <span class="highlight-number">${H.rowNumber(rowNum)}</span>
    </div>`;
}

/** Keep, Maybe or Skip, drawn in the mark's own colour. */
export function reviewSelectHtml(streak) {
  const H = STRINGS.HIGHLIGHTS;
  const options = [
    ['', H.CURATION_UNREVIEWED],
    [CURATION.KEEP, H.CURATION_KEEP],
    [CURATION.MAYBE, H.CURATION_MAYBE],
    [CURATION.SKIP, H.CURATION_SKIP],
  ].map(([value, label]) => `<option value="${escapeHtml(value)}" ${(streak.curation || '') === value ? 'selected' : ''}>${escapeHtml(label)}</option>`).join('');
  return `<select class="streak-curation-select" style="color: ${escapeHtml(REVIEW_COLORS[streak.curation] || 'var(--text-muted)')};" aria-label="${H.REVIEW_LABEL}" title="${escapeHtml(H.REVIEW_TITLE)}">${options}</select>`;
}

/** Time, length and player, the Review mark, and which part of a demo group
 *  it is from (`partChip`, HTML from queue_group_row.js). */
function headHtml({ streak, timeText, durationText, showPlayer, partChip }) {
  const H = STRINGS.HIGHLIGHTS;
  const player = showPlayer
    ? `<span class="streak-player" title="${escapeHtml(streak.target_player || '')}\n${escapeHtml(H.PLAYER_TITLE)}">${escapeHtml(streak.target_player || '')}</span>`
    : '';
  return `<div class="highlight-head">
      <b class="streak-time">${escapeHtml(timeText)}</b><span class="streak-duration">${escapeHtml(durationText)}</span>${player}
      ${reviewSelectHtml(streak)}${partChip}
    </div>`;
}

/** The Status box, with the mark of one set by hand (#105), of a Kill Range
 *  changed since its capture (captured_range.js) and of a take shared with
 *  other highlights, so two that turn Captured together say why. */
export function stateHtml(streak) {
  const H = STRINGS.HIGHLIGHTS;
  const status = streak.status || H.STATUS_UNSET_DEFAULT;
  // Each option in its own colour, not the selected one's (#527).
  const options = H.STATUS_OPTIONS.map((s) =>
    `<option value="${escapeHtml(s)}" style="color: ${escapeHtml(statusColor(s))};" ${s === status ? 'selected' : ''}>${escapeHtml(s)}</option>`).join('');
  const byHand = streak.statusByHand
    ? `<span class="status-by-hand-mark" title="${escapeHtml(H.STATUS_BY_HAND_TITLE)}">${H.STATUS_BY_HAND_MARK}</span>`
    : '';
  const merged = streak.mergedTakeKey
    ? `<span class="highlight-merged-badge" title="${escapeHtml(H.mergedBadgeTitle(streak.mergedCount))}">${escapeHtml(H.mergedTakeBadge(streak.mergedTakeKey.split('/').pop()))}</span>`
    : '';
  const since = changedSinceCapture(streak);
  const changed = since
    ? `<span class="highlight-changed-since" title="${escapeHtml(since.title)}">${escapeHtml(since.label)}</span>`
    : '';
  return `<div class="highlight-state">
      <select class="streak-status-select" aria-label="${H.STATUS_LABEL}" style="color: ${escapeHtml(statusColor(status))};">${options}</select>${byHand}${changed}${merged}
    </div>`;
}

/** What you type about the highlight: its Kill Range, clip name and note. The
 *  clip name's values are set by detail_pane.js, with the automatic name. */
export function fieldsHtml(streak) {
  const H = STRINGS.HIGHLIGHTS;
  const last = Math.max((streak.kills || []).length, 1);
  const narrowed = isRangeModified(streak);
  const box = (cls, label, value) =>
    `<input type="number" class="${cls}" min="1" max="${last}" value="${escapeHtml(value)}" aria-label="${escapeHtml(label)}" />`;
  return `<div class="highlight-fields">
      <div class="highlight-field highlight-range${narrowed ? ' highlight-range-narrowed' : ''}">
        <span>${H.KILL_RANGE_LABEL}</span>
        ${box('kr-start-input', H.KILL_RANGE_FIRST, streak.start_index + 1)}<span>-</span>${box('kr-end-input', H.KILL_RANGE_LAST, streak.end_index + 1)}
        ${narrowed ? `<button type="button" class="kr-reset-btn" title="${H.KR_RESET_TITLE}">↺</button>` : ''}
      </div>
      <label class="highlight-field highlight-clip-name"><span>${H.CLIP_NAME_LABEL}</span>
        <input type="text" class="streak-clip-name-input" spellcheck="false" title="${escapeHtml(placesNow(H.CLIP_NAME_INPUT_TITLE))}" />
      </label>
      <textarea class="streak-notes-input" rows="1" aria-label="${H.NOTES_LABEL}" placeholder="${escapeHtml(H.NOTES_PLACEHOLDER)}">${escapeHtml(streak.notes)}</textarea>
    </div>`;
}

/**
 * The card's inner HTML. `card` is what detail_pane.js worked out:
 * `{ streak, streakIdx, rowNum, skipped, tickTitle, timeText, durationText,
 * showPlayer, partChip, sameNote }`, the last two HTML of their own modules.
 * The same-highlight note sits under the fields, so one that appears while a
 * note is typed grows the card below the box being typed in (#1590).
 */
export function highlightCardHtml(card) {
  const { streak, sameNote } = card;
  const H = STRINGS.HIGHLIGHTS;
  const kills = Number(streak.kill_count) || 0;
  // The scan's weapon chain with the gap before each kill: "K98, (+0:04) K98".
  const weapons = streak.timeline_string || H.fallbackKillCount(kills);
  return `${pickHtml(card)}
    <div class="streak-kills" title="${H.killsTitle(kills)}">${kills}<small>${H.KILLS_UNIT}</small></div>
    <div class="highlight-main">
      ${headHtml(card)}
      <div class="highlight-weapons">${escapeHtml(weapons)}</div>
    </div>
    <div class="highlight-try">${tryButtonsHtml()}</div>
    ${stateHtml(streak)}
    ${fieldsHtml(streak)}
    <div class="same-highlight-slot">${sameNote}</div>
    ${highlightTagsHtml(streak)}`;
}
