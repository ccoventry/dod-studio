// review_settings.js
// The Highlights page's Review controls (Covers, Order, Tick Yes for capture,
// Fast-forward gaps over N s) kept in the settings file, so a choice survives
// a restart. Defaults match settings_manager.rs: All, Chronological, Tick Yes
// on, fast-forward on over 8 s. Likely Keeps' ticks are kept here with them: only
// the new look has boxes for them (likely_keeps_panel.js), but a review plays by them in either look.

import { DEFAULT_LIKELY } from './likely_keeps.js';
import { setSelectKeeping, selectValueKeeping } from './select_keep.js';

export const REVIEW_DEFAULTS = Object.freeze({
  review_covers: 'all',
  review_order: 'time',
  review_tick_yes: true,
  review_fast_forward: true,
  review_fast_forward_gap: 8,
  review_likely_kinds: DEFAULT_LIKELY.kinds,
  review_likely_min_kills: DEFAULT_LIKELY.minKills,
  review_likely_weapon: DEFAULT_LIKELY.weapon,
});

let likely = DEFAULT_LIKELY;

/** Likely Keeps' ticks as they stand: `{ kinds, minKills, weapon }` (likely_keeps.js). */
export function likelyTicks() {
  return likely;
}

/** Changes them; the caller saves the settings. */
export function setLikelyTicks(ticks) {
  likely = ticks;
}

const COVERS = '#review-covers-select';
const ORDER = '#review-order-select';
const TICK_YES = '#review-tick-yes-cb';
const FAST_FORWARD = '#review-fast-forward-cb';
const GAP = '#review-fast-forward-gap';

const el = (selector) => document.querySelector(selector);

/** The controls as settings fields, with the defaults for a missing control. */
export function readReviewSettings() {
  const gap = parseInt(el(GAP)?.value, 10);
  return {
    // A value a newer Studio saved that the select doesn't offer goes back as it was (#1580).
    review_covers: selectValueKeeping(el(COVERS), REVIEW_DEFAULTS.review_covers),
    review_order: selectValueKeeping(el(ORDER), REVIEW_DEFAULTS.review_order),
    review_tick_yes: el(TICK_YES)?.checked ?? REVIEW_DEFAULTS.review_tick_yes,
    review_fast_forward: el(FAST_FORWARD)?.checked ?? REVIEW_DEFAULTS.review_fast_forward,
    review_fast_forward_gap: Number.isFinite(gap) ? gap : REVIEW_DEFAULTS.review_fast_forward_gap,
    review_likely_kinds: [...likely.kinds],
    review_likely_min_kills: likely.minKills,
    review_likely_weapon: likely.weapon,
  };
}

/** The review fields of a loaded settings file, a missing or mistyped
 *  one replaced by its default. */
export function reviewSettingsFrom(settings) {
  const s = { ...REVIEW_DEFAULTS };
  for (const [key, fallback] of Object.entries(REVIEW_DEFAULTS)) {
    const value = settings?.[key];
    if (value != null && typeof value === typeof fallback && Array.isArray(value) === Array.isArray(fallback)) s[key] = value;
  }
  return s;
}

/** Fills the controls from a loaded settings file; a missing field gets its
 *  default. */
export function applyReviewSettings(settings) {
  const s = reviewSettingsFrom(settings);
  setSelectKeeping(el(COVERS), s.review_covers);
  setSelectKeeping(el(ORDER), s.review_order);
  if (el(TICK_YES)) el(TICK_YES).checked = s.review_tick_yes !== false;
  if (el(FAST_FORWARD)) el(FAST_FORWARD).checked = s.review_fast_forward !== false;
  if (el(GAP) && Number.isFinite(Number(s.review_fast_forward_gap))) el(GAP).value = String(s.review_fast_forward_gap);
  likely = { kinds: s.review_likely_kinds, minKills: s.review_likely_min_kills, weapon: s.review_likely_weapon };
}

/** Saves the settings whenever one of the controls changes. */
export function wireReviewSettings(persist) {
  for (const selector of [COVERS, ORDER, TICK_YES, FAST_FORWARD, GAP]) {
    el(selector)?.addEventListener('change', () => { persist?.(); });
  }
}
