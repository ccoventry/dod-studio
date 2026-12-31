import { describe, it, expect, vi } from 'vitest';

vi.mock('./batch_catch_up.js', () => ({ isCatchUpMarking: () => false }));

import { createDemoInUse } from './demo_in_use.js';
import { noteSent } from './batch_highlights.js';

const inUse = (over = {}) => createDemoInUse({ isBatchHeld: () => false, isReviewOf: () => false, ...over });

describe('whether a demo is in use', () => {
  it('a running batch uses the demos it was sent with, and no other', () => {
    const [sent, other] = [{ path: 'a.dem', streaks: [{}] }, { path: 'b.dem', streaks: [{}] }];
    noteSent(sent.streaks);
    const running = inUse({ isBatchHeld: () => true });
    expect([running(sent), running(other), running({ path: 'c.dem' })]).toEqual([true, false, false]);
    expect(inUse()(sent)).toBe(false);
  });

  it('a review uses its demos, but not for the question it asks about one', () => {
    const reviewed = inUse({ isReviewOf: (path) => path === 'a.dem' });
    expect(reviewed({ path: 'a.dem' })).toBe(true);
    expect(reviewed({ path: 'b.dem' })).toBe(false);
    expect(reviewed({ path: 'a.dem' }, { forReview: true })).toBe(false);
  });

  it('any can be one of a batch still to be marked, for a review too', () => {
    expect(inUse({ isMarking: () => true })({ path: 'a.dem' }, { forReview: true })).toBe(true);
  });
});
