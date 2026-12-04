import { describe, it, expect } from 'vitest';
import { markBlockCaptured } from './take_index.js';
import { formatPreviewSize, batchMarkedText } from './capture_pane_logic.js';

describe('formatPreviewSize', () => {
  it('shows megabytes to two decimals', () => {
    expect(formatPreviewSize(0)).toBe('0.00 MB');
    expect(formatPreviewSize(1024 * 1024)).toBe('1.00 MB');
    expect(formatPreviewSize(5.5 * 1024 * 1024)).toBe('5.50 MB');
  });
});

describe('batchMarkedText (#1667)', () => {
  const block = (i) => ({ take_key: `s/b${i}`, source_streak_indices: [i] });
  const newDispatch = () => ({ sessionId: 's', streaks: [1, 2, 3].map((n) => ({ player_index: 1, start_tick: n, end_tick: n + 1 })), demoPaths: ['d1', 'd1', 'd1'] });

  it('counts the highlights marked per clip as well as at the end', () => {
    const dispatch = newDispatch();
    [0, 1].forEach((i) => markBlockCaptured(block(i), dispatch, {}));
    [0, 1, 2].forEach((i) => markBlockCaptured(block(i), dispatch, {}));
    expect(batchMarkedText(dispatch)).toBe(' 3 highlight(s) marked Captured.');
  });

  it('counts a highlight once when its status was reset between the two passes', () => {
    const dispatch = newDispatch();
    markBlockCaptured(block(0), dispatch, {});
    delete dispatch.streaks[0].status;
    [0, 1, 2].forEach((i) => markBlockCaptured(block(i), dispatch, {}));
    expect(batchMarkedText(dispatch)).toBe(' 3 highlight(s) marked Captured.');
  });

  it('says nothing when no highlight was marked', () => {
    expect(batchMarkedText(newDispatch())).toBe('');
  });

  it('says nothing without a dispatch', () => {
    expect(batchMarkedText(null)).toBe('');
  });
});
