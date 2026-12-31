import { describe, it, expect, vi } from 'vitest';

vi.mock('./batch_catch_up.js', () => ({ isCatchUpMarking: () => false }));

import { createDemoInUse } from './demo_in_use.js';

describe('whether a demo is in use', () => {
  it('a review uses its demos, but not for the question it asks about one', () => {
    const reviewed = createDemoInUse({ isReviewOf: (path) => path === 'a.dem' });
    expect(reviewed({ path: 'a.dem' })).toBe(true);
    expect(reviewed({ path: 'b.dem' })).toBe(false);
    expect(reviewed({ path: 'a.dem' }, { forReview: true })).toBe(false);
  });

  it('any can be one of a batch still to be marked, for a review too', () => {
    expect(createDemoInUse({ isReviewOf: () => false, isMarking: () => true })({ path: 'a.dem' }, { forReview: true })).toBe(true);
  });
});
