import { describe, it, expect, vi, afterEach } from 'vitest';
import { applyReviewSettings, readReviewSettings } from './review_settings.js';

/** Enough of a <select> for review_settings.js and select_keep.js. */
function fakeSelect(values) {
  let value = values[0];
  return {
    options: values.map((v) => ({ value: v })),
    get value() { return value; },
    set value(v) { value = values.includes(v) ? v : ''; },
    addEventListener() {},
  };
}

afterEach(() => vi.unstubAllGlobals());

describe('Review controls keep a newer build\'s value (#1580)', () => {
  it('saves a covers and order value the selects do not offer back as it was', () => {
    const controls = {
      '#review-covers-select': fakeSelect(['all', 'unreviewed']),
      '#review-order-select': fakeSelect(['time', 'kills']),
    };
    vi.stubGlobal('document', { querySelector: (sel) => controls[sel] ?? null });
    applyReviewSettings({ review_covers: 'future_covers', review_order: 'score' });
    const read = readReviewSettings();
    expect(read.review_covers).toBe('future_covers');
    expect(read.review_order).toBe('score');
  });

  it('saves Likely Keeps\' ticks back as loaded, a kind only a newer build knows too', () => {
    vi.stubGlobal('document', { querySelector: () => null });
    const ticks = { review_likely_kinds: ['melee', 'a_newer_kind'], review_likely_min_kills: 4, review_likely_weapon: 'Garand' };
    applyReviewSettings(ticks);
    expect(readReviewSettings()).toMatchObject(ticks);
    applyReviewSettings({});
    expect(readReviewSettings()).toMatchObject({ review_likely_kinds: ['kills', 'melee', 'noscope'], review_likely_min_kills: 3 });
  });
});
