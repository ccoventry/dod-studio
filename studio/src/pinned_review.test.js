import { describe, it, expect, vi, afterEach } from 'vitest';
import { pinnedReviewAction, foldersToUnpin, offerPinnedReview, getPinnedReviewed, setPinnedReviewed } from './pinned_review.js';

describe('pinnedReviewAction (#533)', () => {
  it('offers the list once, when there are pins', () => {
    expect(pinnedReviewAction({ reviewed: false, pinned: ['D:/demos'], setupOpen: false })).toBe('offer');
    expect(pinnedReviewAction({ reviewed: true, pinned: ['D:/demos'], setupOpen: false })).toBe('skip');
  });

  it('marks it done with no pins, so later pins are never listed', () => {
    expect(pinnedReviewAction({ reviewed: false, pinned: [], setupOpen: false })).toBe('mark');
    expect(pinnedReviewAction({ reviewed: false, pinned: undefined, setupOpen: true })).toBe('mark');
  });

  it('waits for the next launch while the Setup window is open', () => {
    expect(pinnedReviewAction({ reviewed: false, pinned: ['D:/demos'], setupOpen: true })).toBe('skip');
  });
});

describe('foldersToUnpin', () => {
  it('is the folders left unticked, in order', () => {
    expect(foldersToUnpin(['A', 'B', 'C'], ['B'])).toEqual(['A', 'C']);
    expect(foldersToUnpin(['A', 'B'], ['A', 'B'])).toEqual([]);
  });
});

describe('offerPinnedReview without pins', () => {
  it('saves that the look ran and touches no pins', async () => {
    setPinnedReviewed(false);
    let saves = 0;
    let unpinned = null;
    await offerPinnedReview({
      getPinned: () => [],
      unpin: async (d) => { unpinned = d; },
      persist: async () => { saves += 1; },
    });
    expect(getPinnedReviewed()).toBe(true);
    expect(saves).toBe(1);
    expect(unpinned).toBe(null);
  });

  it('does nothing once it has run', async () => {
    setPinnedReviewed(true);
    let saves = 0;
    await offerPinnedReview({ getPinned: () => ['D:/x'], unpin: async () => {}, persist: async () => { saves += 1; } });
    expect(saves).toBe(0);
  });

  it('reads a missing setting as not run yet', () => {
    setPinnedReviewed(undefined);
    expect(getPinnedReviewed()).toBe(false);
  });
});

describe('offerPinnedReview with another dialog open', () => {
  afterEach(() => vi.unstubAllGlobals());

  /** A page the list can open on; `opened` holds what was put on it. */
  function page() {
    const opened = [];
    const element = () => ({
      style: {}, dataset: {}, append: () => {}, remove: () => {}, addEventListener: (_, click) => click(),
    });
    vi.stubGlobal('document', { createElement: element, body: { append: (el) => opened.push(el.id) } });
    return opened;
  }

  /** Runs the offer with a dialog open for `waits` looks; `onWait(n)` runs at
   *  each. Resolves what was on the page at each wait and at the end. */
  async function offerBehindDialog({ waits, onWait = () => {}, ...app }) {
    const opened = page();
    setPinnedReviewed(false);
    let waited = 0;
    const openedWhileWaiting = [];
    await offerPinnedReview({
      getPinned: () => ['D:/demos'],
      unpin: async () => {},
      persist: async () => {},
      dialogOpen: () => waited < waits,
      wait: async () => { openedWhileWaiting.push(...opened); waited += 1; onWait(waited); },
      ...app,
    });
    return { opened, openedWhileWaiting, waited };
  }

  it('the list waits until that dialog closes', async () => {
    const { opened, openedWhileWaiting, waited } = await offerBehindDialog({ waits: 3 });
    expect(waited).toBe(3);
    expect(openedWhileWaiting).toEqual([]);
    expect(opened).toEqual(['pinned-review-modal']);
    expect(getPinnedReviewed()).toBe(true);
  });

  it('Setup opened meanwhile leaves the list for the next launch', async () => {
    let setupOpen = false;
    const { opened } = await offerBehindDialog({
      waits: 2, onWait: () => { setupOpen = true; }, isSetupOpen: () => setupOpen,
    });
    expect(opened).toEqual([]);
    expect(getPinnedReviewed()).toBe(false);
  });
});
