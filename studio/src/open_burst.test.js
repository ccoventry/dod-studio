import { describe, it, expect } from 'vitest';
import { createBurst, SAME_BURST_MS } from './open_burst.js';

describe('createBurst', () => {
  it('a batch soon after the first sees what it opened', () => {
    const b = createBurst();
    expect(b.begin(1000, 1000)).toEqual({ project: null, demo: null });
    b.setProject('p'); b.setDemo('a.dem');
    expect(b.begin(1000 + SAME_BURST_MS - 1, 2000)).toEqual({ project: 'p', demo: 'a.dem' });
  });

  it('the window counts from the burst start, not from each batch', () => {
    const b = createBurst();
    b.begin(1000, 1000); b.setDemo('a.dem');
    b.begin(1900, 1900);
    expect(b.begin(2100, 2100)).toEqual({ project: null, demo: null });
  });

  it('a batch nobody handed over starts a burst of its own', () => {
    const b = createBurst();
    b.begin(null, 5); b.setDemo('a.dem');
    expect(b.begin(null, 6).demo).toBeNull();
  });

  it('an answered question leaves no demo to list again', () => {
    const b = createBurst();
    b.begin(1000, 1000); b.setDemo('a.dem'); b.setDemo(null);
    expect(b.begin(1200, 1200).demo).toBeNull();
  });
});
