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

  it('keeps a rescan of a queued path, and demos with no key', () => {
    const queued = [demo('C:\\demos\\a.dem', '10-aa')];
    const rescan = demo('C:\\demos\\a.dem', '10-aa');
    const noKey = demo('C:\\demos\\old.dem', '');
    const { keep, copies } = splitIdenticalCopies(queued, [rescan, noKey]);
    expect(keep).toEqual([rescan, noKey]);
    expect(copies).toEqual([]);
  });
});

// #2059: an interrupted copy can have the whole demo's size, and so its key.
describe('splitIdenticalCopies beside a demo cut off before its end', () => {
  const cut = (path) => ({ ...demo(path, '10-aa'), damage: { reason: 'the file was cut off before its end' } });
  const gapAndCut = (path) => ({ ...demo(path, '10-aa'), damage: { reason: 'message length too long' }, lost_directory: true });
  const gap = (path) => ({ ...demo(path, '10-aa'), damage: { reason: 'message length too long' }, lost_directory: false });
  const whole = (path) => ({ ...demo(path, '10-aa'), damage: null });

  it('keeps the whole demo, once', () => {
    for (const queued of [cut('C:/d/a.dem'), gapAndCut('C:/d/a.dem')]) {
      const [b, c] = [whole('C:/d/b.dem'), whole('C:/d/c.dem')];
      expect(splitIdenticalCopies([queued], [b, c])).toEqual({ keep: [b], copies: [{ demo: c, sameAs: b }] });
      expect(splitIdenticalCopies([queued, b], [c])).toEqual({ keep: [], copies: [{ demo: c, sameAs: b }] });
      expect(splitIdenticalCopies([b, queued], [c])).toEqual({ keep: [], copies: [{ demo: c, sameAs: b }] });
    }
  });

  it('keeps a copy with its end and a gap of its own, as the scan does', () => {
    const g = gap('C:/d/b.dem');
    expect(splitIdenticalCopies([cut('C:/d/a.dem')], [g])).toEqual({ keep: [g], copies: [] });
  });

  it('keeps the whole demo beside a row an older build read damaged or empty, and skips the next copy', () => {
    const [w, w2] = ['b', 'c'].map((n) => ({ ...whole(`C:/d/${n}.dem`), playback_frames: 900, lost_directory: false }));
    for (const old of [{ damage: { reason: 'message length too long' } }, { damage: null, playback_frames: 0 }]) {
      const row = { ...demo('C:/d/a.dem', '10-aa'), ...old };
      expect(splitIdenticalCopies([row], [w])).toEqual({ keep: [w], copies: [] });
      expect(splitIdenticalCopies([row, w], [w2]).copies).toEqual([{ demo: w2, sameAs: w }]);
      expect(splitIdenticalCopies([row], [gap('C:/d/b.dem')]).keep).toEqual([]);
    }
  });

  it('goes by what a queued demo scanned again is now, in any order', () => {
    const [row, copy] = [demo('C:/d/match.dem', ''), demo('C:/d/a copy.dem', '10-aa')];
    const fresh = demo(row.path, '10-aa');
    for (const scanned of [[copy, fresh], [fresh, copy]]) {
      expect(splitIdenticalCopies([row], scanned)).toEqual({ keep: [fresh], copies: [{ demo: copy, sameAs: fresh }] });
    }
    // Another demo recorded over the row's file: the old one is no copy of it.
    const [other, old] = [demo('C:/d/a.dem', '20-bb'), demo('C:/d/a_old.dem', '10-aa')];
    expect(splitIdenticalCopies([demo('C:/d/a.dem', '10-aa')], [old, other])).toEqual({ keep: [old, other], copies: [] });
  });

  it('still skips another cut-off copy, and any copy of a demo with only a gap', () => {
    const [a, b] = [cut('C:/d/a.dem'), cut('C:/d/b.dem')];
    expect(splitIdenticalCopies([a], [b]).copies).toEqual([{ demo: b, sameAs: a }]);
    const g = gap('C:/d/a.dem');
    expect(splitIdenticalCopies([g], [gap('C:/d/b.dem')]).keep).toEqual([]);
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
