import { describe, it, expect } from 'vitest';
import { formatPreviewSize } from './capture_pane_logic.js';

describe('formatPreviewSize', () => {
  it('shows megabytes to two decimals', () => {
    expect(formatPreviewSize(0)).toBe('0.00 MB');
    expect(formatPreviewSize(1024 * 1024)).toBe('1.00 MB');
    expect(formatPreviewSize(5.5 * 1024 * 1024)).toBe('5.50 MB');
  });
});

describe('batch marked count (#1667)', () => {
  it('adds the per-clip marks to the end-of-batch ones', async () => {
    const { addClipMarked, batchMarkedCount } = await import('./capture_pane_logic.js');
    const dispatch = {};
    addClipMarked(dispatch, 1);
    addClipMarked(dispatch, 1);
    expect(batchMarkedCount(dispatch, 1)).toBe(3);
  });

  it('is just the end count with no per-clip marks or no dispatch', async () => {
    const { addClipMarked, batchMarkedCount } = await import('./capture_pane_logic.js');
    addClipMarked(null, 2);
    addClipMarked({}, 0);
    expect(batchMarkedCount({}, 2)).toBe(2);
    expect(batchMarkedCount(null, 0)).toBe(0);
  });

  it('counts a 3-highlight batch fully when two were marked per clip', async () => {
    const { addClipMarked, batchMarkedCount } = await import('./capture_pane_logic.js');
    const { markBlockCaptured } = await import('./take_index.js');
    const streaks = [{ id: 'a' }, { id: 'b' }, { id: 'c' }];
    const dispatch = { sessionId: 's', streaks, demoPaths: ['d1', 'd1', 'd1'] };
    [0, 1].forEach((i) => addClipMarked(dispatch, markBlockCaptured({ take_key: `s/b${i}`, source_streak_indices: [i] }, dispatch, {}).advanced));
    let atEnd = 0;
    [0, 1, 2].forEach((i) => { atEnd += markBlockCaptured({ take_key: `s/b${i}`, source_streak_indices: [i] }, dispatch, {}).advanced; });
    expect(atEnd).toBe(1);
    expect(batchMarkedCount(dispatch, atEnd)).toBe(3);
  });
});
