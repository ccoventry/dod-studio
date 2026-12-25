import { describe, it, expect } from 'vitest';
import { splitIdenticalCopies, splitKeptOriginals } from './demo_copies.js';

const demo = (path, file_key) => ({ path, file_key });

describe('splitIdenticalCopies', () => {
  it('skips a copy of a queued demo under another name', () => {
    const queued = [demo('C:\\demos\\a.dem', '10-aa')];
    const copy = demo('C:\\elsewhere\\a copy.dem', '10-aa');
    const other = demo('C:\\demos\\b.dem', '20-bb');
    const { keep, copies } = splitIdenticalCopies(queued, [copy, other]);
    expect(keep).toEqual([other]);
    expect(copies).toEqual([{ demo: copy, sameAs: queued[0] }]);
  });

  it('keeps the first of two copies found in one scan', () => {
    const first = demo('C:\\demos\\a.dem', '10-aa');
    const second = demo('C:\\demos\\a2.dem', '10-aa');
    const { keep, copies } = splitIdenticalCopies([], [first, second]);
    expect(keep).toEqual([first]);
    expect(copies).toEqual([{ demo: second, sameAs: first }]);
  });

  it('keeps a demo that ends differently from the one with its key, unless an end is not known', () => {
    const withEnd = (path, file_tail) => ({ ...demo(path, '10-aa'), file_tail });
    const queued = [withEnd('C:\\demos\\a.dem', 'e1')];
    const damaged = withEnd('C:\\demos\\damaged.dem', 'e2');
    const itsCopy = withEnd('C:\\demos\\damaged copy.dem', 'e2');
    const { keep, copies } = splitIdenticalCopies(queued, [damaged, itsCopy]);
    expect(keep).toEqual([damaged]);
    expect(copies).toEqual([{ demo: itsCopy, sameAs: damaged }]);
    expect(splitIdenticalCopies([demo('C:\\demos\\old.dem', '10-aa')], [damaged]).keep).toEqual([]);
  });

  it('keeps a rescan of a queued path, and demos with no key', () => {
    const queued = [demo('C:\\demos\\a.dem', '10-aa')];
    const rescan = demo('C:\\demos\\a.dem', '10-aa');
    const noKey = demo('C:\\demos\\old.dem', '');
    const { keep, copies } = splitIdenticalCopies(queued, [rescan, noKey]);
    expect(keep).toEqual([rescan, noKey]);
    expect(copies).toEqual([]);
  });
});

describe('splitKeptOriginals', () => {
  it('sets kept protocol-47 originals apart from identical copies', () => {
    const kept = { path: 'D:/d/x_p47.dem', same_as: 'D:/d/x.dem', queued: true, kept_original: true };
    const copy = { path: 'D:/d/y copy.dem', same_as: 'D:/d/y.dem', queued: true, kept_original: false };
    expect(splitKeptOriginals([kept, copy])).toEqual({ kept: [kept], rest: [copy] });
    expect(splitKeptOriginals(undefined)).toEqual({ kept: [], rest: [] });
  });
});
