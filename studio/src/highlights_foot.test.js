import { describe, it, expect } from 'vitest';
import { isNews } from './highlights_foot.js';

describe('a batch that ended, as Demos says it', () => {
  const batch = { ended: 5, uids: ['D:/a.dem#2#10#30'], rows: null };

  it('is news until the Clips page showed it', () => {
    expect(isNews(batch, { seen: null, paths: ['D:/a.dem'] })).toBe(true);
    expect(isNews(batch, { seen: 4, paths: ['D:/a.dem'] })).toBe(true);
    expect(isNews(batch, { seen: 5, paths: ['D:/a.dem'] })).toBe(false);
    expect(isNews(null, { seen: null, paths: ['D:/a.dem'] })).toBe(false);
  });

  it('is not news in another project, also with nothing captured', () => {
    expect(isNews(batch, { seen: null, paths: ['D:/b.dem'] })).toBe(false);
    expect(isNews(batch, { seen: null, paths: [] })).toBe(false);
    expect(isNews({ ...batch, uids: [] }, { seen: null, paths: ['D:/b.dem'] })).toBe(false);
  });
});
