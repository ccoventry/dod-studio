import { describe, it, expect } from 'vitest';
import { splitIdenticalCopies, splitKeptOriginals, withoutRemoved } from './demo_copies.js';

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

  it('takes a queued path written another way for that demo, not a copy of it', () => {
    const queued = [demo('D:\\Demos\\A.dem', '10-aa')];
    const again = demo('d:/demos/a.dem', '10-aa');
    expect(splitIdenticalCopies(queued, [again])).toEqual({ keep: [again], copies: [] });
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

  // #1584: a copy damaged in its middle has the whole demo's size, start and end.
  it('keeps a demo that the scan read whole and found to differ, from that one only', () => {
    const withEnd = (path, file_full) => ({ ...demo(path, '10-aa'), file_tail: 'e1', file_full });
    const queued = [withEnd('C:\\demos\\whole.dem', 'w')];
    const stick = withEnd('D:\\stick\\whole.dem', 's');
    const again = withEnd('D:\\stick\\again.dem');
    expect(splitIdenticalCopies(queued, [stick, again])).toEqual({ keep: [stick], copies: [{ demo: again, sameAs: queued[0] }] });
    expect(splitIdenticalCopies(queued, [{ ...stick, file_full: undefined }]).keep).toEqual([]);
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

  // With both ends saved (#1972) they alone tell the two apart.
  it('goes by the ends where both are known', () => {
    const ending = (d, file_tail) => ({ ...d, file_tail });
    const [row, w, w2] = [ending(cut('C:/d/a.dem'), 'cut'), ending(whole('C:/d/b.dem'), 'end'), ending(whole('C:/d/c.dem'), 'end')];
    expect(splitIdenticalCopies([row], [w, w2])).toEqual({ keep: [w], copies: [{ demo: w2, sameAs: w }] });
    const again = ending(cut('C:/d/d.dem'), 'cut');
    // Even beside a whole one that says nothing of its end.
    expect(splitIdenticalCopies([whole('C:/d/old.dem'), row], [again]).copies).toEqual([{ demo: again, sameAs: row }]);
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

describe('withoutRemoved', () => {
  it('leaves out a demo that lost its row while it was scanned, and keeps the rest', () => {
    const asked = [demo('D:\\a.dem', '1'), demo('D:\\b.dem', '2')];
    const scanned = [demo('D:\\a.dem', '1'), demo('d:/B.dem', '2'), demo('D:\\new.dem', '3')];
    expect(withoutRemoved(scanned, asked, [asked[1]])).toEqual(scanned.slice(1));
  });
});
