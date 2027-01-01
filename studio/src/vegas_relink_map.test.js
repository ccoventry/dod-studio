import { describe, it, expect } from 'vitest';
import { recordRender, relocateRender, rendersOf, forgetRender } from './take_renders.js';
import {
  movesFromRecord, movesFromBackup, mergeMoves,
  relinkMap, moveCounts, relinkDefaultPath,
} from './vegas_relink_map.js';

const render = (started, path, extra = {}) => ({
  started_unix_ms: started, stream: 'all', codec: 'prores', fps: 60, outcome: 'finished', output_path: path, ...extra,
});

/** Moves `takeKey`'s render started at `started` to `to`, as Find Moved Videos does. */
function move(index, takeKey, started, to) {
  const known = rendersOf(index, takeKey).find((r) => r.started_unix_ms === started);
  relocateRender(index, takeKey, known, { output_path: to });
}

/** A project file's text with these renders, as a backup holds them. */
const backup = (takeRenders) => JSON.stringify({ version: '0.12.0', takeIndex: {}, takeRenders });

const fromRecord = (index) => mergeMoves(index, movesFromRecord(index)).moves;
const reusedFromRecord = (index) => mergeMoves(index, movesFromRecord(index)).reused;

describe('the relink list from the moves Studio kept', () => {
  it('maps every old path of every render to where it is now', () => {
    const index = { a: ['u1'], b: ['u2'] };
    recordRender(index, 'a', render(1, 'E:\\Unsorted\\a.mov'));
    recordRender(index, 'b', render(2, 'E:\\Unsorted\\b.mov'));
    move(index, 'a', 1, 'F:\\sorted\\a.mov');
    move(index, 'a', 1, 'H:\\Movie\\a.mov');
    expect(fromRecord(index)).toEqual([
      { from: 'E:\\Unsorted\\a.mov', to: 'H:\\Movie\\a.mov', why: 'moved' },
      { from: 'F:\\sorted\\a.mov', to: 'H:\\Movie\\a.mov', why: 'moved' },
    ]);
  });

  it('writes the size Studio recorded for each video, so the script can check the file there is it (#1526)', () => {
    const index = { a: ['u1'], b: ['u2'] };
    recordRender(index, 'a', render(1, 'E:/a.mov', { output_size_bytes: 1234 }));
    recordRender(index, 'b', render(2, 'E:/b.mov'));
    move(index, 'a', 1, 'H:/a.mov');
    move(index, 'b', 2, 'H:/b.mov');
    expect(fromRecord(index)).toEqual([
      { from: 'E:/a.mov', to: 'H:/a.mov', why: 'moved', size_bytes: 1234 },
      { from: 'E:/b.mov', to: 'H:/b.mov', why: 'moved' },
    ]);
  });

  it('is empty for a project whose videos never moved, or never rendered', () => {
    const index = { a: ['u1'] };
    expect(fromRecord(index)).toEqual([]);
    recordRender(index, 'a', render(1, 'E:/a.mov'));
    expect(fromRecord(index)).toEqual([]);
    expect(fromRecord(undefined)).toEqual([]);
  });

  it('never maps a path a later render was saved to after the video there moved away', () => {
    const index = { a: ['u1'] };
    recordRender(index, 'a', render(1, 'E:/clip.mov'));
    move(index, 'a', 1, 'H:/movie/clip.mov');
    // A render made afterwards wrote the same name again: E:/clip.mov is that render now.
    recordRender(index, 'a', render(5, 'E:/clip.mov'));
    expect(fromRecord(index)).toEqual([]);
    expect(reusedFromRecord(index)).toEqual([{ path: 'E:/clip.mov', could_be: ['E:/clip.mov', 'H:/movie/clip.mov'] }]);
  });

  it('never maps a path a newer render overwrote and then moved: the older clip may be the one meant', () => {
    const index = { a: ['u1'] };
    // The old render's file was overwritten by the newer render (Find Moved
    // Videos calls it superseded and leaves its record), which then moved.
    // A VEGAS clip at E:/clip.mov may be the old capture, which is gone, so
    // the newer one is never put in its place (#1526).
    recordRender(index, 'a', render(1, 'E:/clip.mov'));
    recordRender(index, 'a', render(5, 'E:/clip.mov'));
    move(index, 'a', 5, 'H:/movie/clip.mov');
    expect(fromRecord(index)).toEqual([]);
    expect(reusedFromRecord(index)).toEqual([{ path: 'E:/clip.mov', could_be: ['E:/clip.mov', 'H:/movie/clip.mov'] }]);
  });
});

describe('names reused across rename passes (#1526)', () => {
  // Three clips renamed twice, with Find Moved Videos after each pass:
  // pass 1 names them R01, R02, R03; pass 2 shifts x and y up one (x takes
  // the R03 that y had, y takes R04) and leaves z.
  function twoPasses() {
    const index = { x: ['u1'], y: ['u2'], z: ['u3'] };
    recordRender(index, 'x', render(3, 'E:/cap/x.mov'));
    recordRender(index, 'y', render(2, 'E:/cap/y.mov'));
    recordRender(index, 'z', render(1, 'E:/cap/z.mov'));
    move(index, 'x', 3, 'H:/m/R02.mov');
    move(index, 'y', 2, 'H:/m/R03.mov');
    move(index, 'z', 1, 'H:/m/R01.mov');
    move(index, 'y', 2, 'H:/m/R04.mov');
    move(index, 'x', 3, 'H:/m/R03.mov');
    return index;
  }

  it('maps every path only one clip ever had straight to where that clip is now', () => {
    expect(fromRecord(twoPasses())).toEqual([
      { from: 'E:/cap/x.mov', to: 'H:/m/R03.mov', why: 'moved' },
      { from: 'H:/m/R02.mov', to: 'H:/m/R03.mov', why: 'moved' },
      { from: 'E:/cap/y.mov', to: 'H:/m/R04.mov', why: 'moved' },
      { from: 'E:/cap/z.mov', to: 'H:/m/R01.mov', why: 'moved' },
    ]);
  });

  it('lists the name two clips had as reused, with both clips now, and maps it nowhere', () => {
    const { moves, reused } = mergeMoves(twoPasses(), movesFromRecord(twoPasses()));
    expect(moves.some((m) => m.from === 'H:/m/R03.mov')).toBe(false);
    expect(reused).toEqual([{ path: 'H:/m/R03.mov', could_be: ['H:/m/R03.mov', 'H:/m/R04.mov'] }]);
    // No move ends on a path that another move starts from, so no reader
    // can chain one clip on to another clip's file.
    const froms = new Set(moves.map((m) => m.from.toLowerCase()));
    expect(moves.filter((m) => froms.has(m.to.toLowerCase()))).toEqual([]);
  });

  it('is the same whichever clip was rendered first', () => {
    const index = { x: ['u1'], y: ['u2'] };
    recordRender(index, 'x', render(1, 'E:/x.mov'));
    recordRender(index, 'y', render(9, 'E:/y.mov'));
    move(index, 'y', 9, 'H:/R03.mov');
    move(index, 'y', 9, 'H:/R04.mov');
    move(index, 'x', 1, 'H:/R03.mov');
    expect(reusedFromRecord(index).map((r) => r.path)).toEqual(['H:/R03.mov']);
    expect(fromRecord(index).map((m) => m.from)).toEqual(['E:/x.mov', 'E:/y.mov']);
  });

  it('two clips that swap names: neither old name is mapped', () => {
    const index = { a: ['u1'], b: ['u2'] };
    recordRender(index, 'a', render(1, 'H:/A.mov'));
    recordRender(index, 'b', render(2, 'H:/B.mov'));
    move(index, 'a', 1, 'H:/tmp.mov');
    move(index, 'b', 2, 'H:/A.mov');
    move(index, 'a', 1, 'H:/B.mov');
    const { moves, reused } = mergeMoves(index, movesFromRecord(index));
    expect(moves).toEqual([{ from: 'H:/tmp.mov', to: 'H:/B.mov', why: 'moved' }]);
    expect(reused.map((r) => r.path).sort()).toEqual(['H:/A.mov', 'H:/B.mov']);
  });

  it('two clips that each left the same path (case and slashes ignored) are reused, not newest-wins', () => {
    const index = { a: ['u1'], b: ['u2'] };
    recordRender(index, 'a', render(1, 'E:/clip.mov'));
    move(index, 'a', 1, 'H:/a.mov');
    recordRender(index, 'b', render(5, 'e:\\CLIP.mov'));
    move(index, 'b', 5, 'H:/b.mov');
    expect(fromRecord(index)).toEqual([]);
    expect(reusedFromRecord(index)).toEqual([{ path: 'E:/clip.mov', could_be: ['H:/a.mov', 'H:/b.mov'] }]);
  });

  it('only knows the names Find Moved Videos saw: a pass it never scanned leaves no trace (why the docs say scan after each pass)', () => {
    // Pass 1 renames x to R03 with no scan after it; pass 2 renames x to R04
    // and y to R03, then Find Moved Videos runs. A .veg saved after pass 1
    // has x at R03, but nothing Studio kept says R03 was ever x's: the list
    // maps R03 as y's new file and marks nothing reused.
    const index = { x: ['u1'], y: ['u2'] };
    recordRender(index, 'x', render(1, 'E:/x.mov'));
    recordRender(index, 'y', render(2, 'E:/y.mov'));
    move(index, 'x', 1, 'H:/R04.mov');
    move(index, 'y', 2, 'H:/R03.mov');
    const { moves, reused } = mergeMoves(index, movesFromRecord(index));
    expect(moves).toEqual([
      { from: 'E:/x.mov', to: 'H:/R04.mov', why: 'moved' },
      { from: 'E:/y.mov', to: 'H:/R03.mov', why: 'moved' },
    ]);
    expect(reused).toEqual([]);
  });
});

describe('a forgotten video (#1866)', () => {
  it('gets no move: it was deleted on purpose, and Find Moved Videos no longer looks for it', () => {
    const index = { a: ['u1'], b: ['u2'] };
    recordRender(index, 'a', render(1, 'E:/a.mov'));
    recordRender(index, 'b', render(2, 'E:/b.mov'));
    move(index, 'a', 1, 'H:/a.mov');
    move(index, 'b', 2, 'H:/b.mov');
    forgetRender(index, 'a', rendersOf(index, 'a')[0]);
    expect(fromRecord(index)).toEqual([{ from: 'E:/b.mov', to: 'H:/b.mov', why: 'moved' }]);
    expect(reusedFromRecord(index)).toEqual([]);
  });

  it('a path it had is still reused, not mapped to the other video that had it (#1526)', () => {
    const index = { a: ['u1'], b: ['u2'] };
    recordRender(index, 'a', render(1, 'E:/clip.mov'));
    move(index, 'a', 1, 'H:/a.mov');
    recordRender(index, 'b', render(5, 'E:/clip.mov'));
    move(index, 'b', 5, 'H:/b.mov');
    forgetRender(index, 'a', rendersOf(index, 'a')[0]);
    expect(fromRecord(index)).toEqual([]);
    expect(reusedFromRecord(index)).toEqual([{ path: 'E:/clip.mov', could_be: ['H:/b.mov'] }]);
  });

  it('a backup matches it but maps nothing to it, and the paths it had there stay reused', () => {
    const index = { a: ['u1'], b: ['u2'] };
    recordRender(index, 'a', render(1, 'H:/a.mov'));
    recordRender(index, 'b', render(2, 'H:/b.mov'));
    forgetRender(index, 'a', rendersOf(index, 'a')[0]);
    const { moves, matched, unmatched, unmatchedPaths } = movesFromBackup(index, backup({
      a: [render(1, 'E:/clip.mov')],
      b: [render(2, 'E:/clip.mov')],
    }));
    expect({ matched, unmatched, unmatchedPaths }).toEqual({ matched: 2, unmatched: 0, unmatchedPaths: [] });
    expect(moves.filter((m) => !m.forgotten).map((m) => m.to)).toEqual(['H:/b.mov']);
    const merged = mergeMoves(index, moves, unmatchedPaths);
    expect(merged.moves).toEqual([]);
    expect(merged.reused).toEqual([{ path: 'E:/clip.mov', could_be: ['H:/b.mov'] }]);
  });

  it('a path it had that a later video was saved at, never moved, is still reused (#1526)', () => {
    const index = { a: ['u1'], b: ['u2'] };
    recordRender(index, 'a', render(1, 'E:/clip.mov'));
    move(index, 'a', 1, 'H:/a.mov');
    recordRender(index, 'b', render(5, 'E:/clip.mov'));
    forgetRender(index, 'a', rendersOf(index, 'a')[0]);
    expect(fromRecord(index)).toEqual([]);
    expect(reusedFromRecord(index)).toEqual([{ path: 'E:/clip.mov', could_be: ['E:/clip.mov'] }]);
  });

  it('the same from a backup: its old path, where a later video now is, is still reused', () => {
    const index = { a: ['u1'], b: ['u2'] };
    recordRender(index, 'a', render(1, 'H:/a.mov'));
    recordRender(index, 'b', render(5, 'E:/clip.mov'));
    forgetRender(index, 'a', rendersOf(index, 'a')[0]);
    const { moves, matched, unmatchedPaths } = movesFromBackup(index, backup({ a: [render(1, 'E:/clip.mov')] }));
    expect(matched).toBe(1);
    const merged = mergeMoves(index, moves, unmatchedPaths);
    expect(merged.moves).toEqual([]);
    expect(merged.reused).toEqual([{ path: 'E:/clip.mov', could_be: ['E:/clip.mov'] }]);
  });

  it('a path only it had gives no move and no reused name, from the record or a backup', () => {
    const index = { a: ['u1'] };
    recordRender(index, 'a', render(1, 'E:/clip.mov'));
    move(index, 'a', 1, 'H:/a.mov');
    forgetRender(index, 'a', rendersOf(index, 'a')[0]);
    const fromCopy = movesFromBackup(index, backup({ a: [render(1, 'F:/old.mov')] }));
    const merged = mergeMoves(index, [...movesFromRecord(index), ...fromCopy.moves], fromCopy.unmatchedPaths);
    expect(merged).toEqual({ moves: [], reused: [] });
  });

  it('a path only forgotten videos had gives no move and no reused name: no clip there can be pointed anywhere', () => {
    const index = { a: ['u1'], b: ['u2'] };
    recordRender(index, 'a', render(1, 'E:/clip.mov'));
    move(index, 'a', 1, 'H:/a.mov');
    recordRender(index, 'b', render(5, 'E:/clip.mov'));
    forgetRender(index, 'a', rendersOf(index, 'a')[0]);
    forgetRender(index, 'b', rendersOf(index, 'b')[0]);
    expect(mergeMoves(index, movesFromRecord(index))).toEqual({ moves: [], reused: [] });
  });

  it('the same for a path a forgotten video and a backup render no longer in the project had', () => {
    const index = { a: ['u1'] };
    recordRender(index, 'a', render(1, 'H:/a.mov'));
    forgetRender(index, 'a', rendersOf(index, 'a')[0]);
    const { moves, unmatchedPaths } = movesFromBackup(index, backup({
      a: [render(1, 'E:/clip.mov')],
      gone: [render(9, 'E:/clip.mov')],
    }));
    expect(unmatchedPaths).toEqual(['E:/clip.mov']);
    expect(mergeMoves(index, moves, unmatchedPaths)).toEqual({ moves: [], reused: [] });
  });
});

describe('the relink list from a project backup', () => {
  it('matches renders by take key, start and stream and maps backup path to path now', () => {
    const index = { a: ['u1'], b: ['u2'] };
    recordRender(index, 'a', render(1, 'H:/movie/a.mov'));
    recordRender(index, 'b', render(2, 'E:/b.mov'));
    recordRender(index, 'b', render(2, 'E:/b_hud.mov', { stream: 'hud:hudcolor' }));
    const { moves, matched, unmatched } = movesFromBackup(index, backup({
      a: [render(1, 'E:/Unsorted/a.mov')],
      b: [render(2, 'E:/b.mov'), render(2, 'D:/old/b_hud.mov', { stream: 'hud:hudcolor' })],
      gone: [render(9, 'E:/gone.mov')],
    }));
    expect({ matched, unmatched }).toEqual({ matched: 3, unmatched: 1 });
    expect(mergeMoves(index, moves).moves).toEqual([
      { from: 'E:/Unsorted/a.mov', to: 'H:/movie/a.mov', why: 'moved' },
      { from: 'D:/old/b_hud.mov', to: 'E:/b_hud.mov', why: 'moved' },
    ]);
  });

  it('adds to the moves Studio kept, once per old path', () => {
    const index = { a: ['u1'] };
    recordRender(index, 'a', render(1, 'E:/a.mov'));
    move(index, 'a', 1, 'H:/a.mov');
    const { moves } = movesFromBackup(index, backup({ a: [render(1, 'e:\\A.MOV')] }));
    expect(mergeMoves(index, [...movesFromRecord(index), ...moves]).moves).toEqual([
      { from: 'E:/a.mov', to: 'H:/a.mov', why: 'moved' },
    ]);
  });

  it('a path a render the project no longer has also had is reused, not mapped to the render still here', () => {
    const index = { a: ['u1'] };
    recordRender(index, 'a', render(1, 'H:/R01.mov'));
    // The backup has a render of another take at the same old path, since
    // dropped from the project: a VEGAS clip there may be that one.
    const { moves, unmatchedPaths } = movesFromBackup(index, backup({
      a: [render(1, 'E:/clip.mov')],
      gone: [render(9, 'E:/clip.mov', { moved_from: ['E:/older.mov'] })],
    }));
    expect(unmatchedPaths).toEqual(['E:/clip.mov', 'E:/older.mov']);
    expect(mergeMoves(index, moves).moves).toEqual([{ from: 'E:/clip.mov', to: 'H:/R01.mov', why: 'moved' }]);
    const merged = mergeMoves(index, moves, unmatchedPaths);
    expect(merged.moves).toEqual([]);
    expect(merged.reused).toEqual([{ path: 'E:/clip.mov', could_be: ['H:/R01.mov'] }]);
  });

  it('reads an older project file format, and refuses text that is not a project', () => {
    const index = { a: ['u1'] };
    recordRender(index, 'a', render(1, 'H:/a.mov'));
    // No schema: the oldest format; migrations run on it as on an open.
    expect(movesFromBackup(index, JSON.stringify({ takeRenders: { a: [render(1, 'E:/a.mov')] } })).matched).toBe(1);
    expect(() => movesFromBackup(index, 'not json')).toThrow();
    expect(() => movesFromBackup(index, '[1,2]')).toThrow('not a project file');
    expect(movesFromBackup(index, backup(undefined)).moves).toEqual([]);
  });
});

describe('the file', () => {
  it('has the format, version and moves, and counts the moves', () => {
    const moves = [{ from: 'a', to: 'b', why: 'moved' }, { from: 'c', to: 'd', why: 'moved' }];
    const reused = [{ path: 'e', could_be: ['f', 'g'] }];
    expect(relinkMap(moves, reused)).toEqual({ format: 'dodstudio-relink-map', version: 1, moves, reused });
    expect(relinkMap(moves).reused).toEqual([]);
    expect(moveCounts(moves, reused)).toEqual({ moved: 2, reused: 1 });
  });

  it('opens the save dialog in the folder holding most of the videos now', () => {
    const index = { a: ['u1'], b: ['u2'], c: ['u3'] };
    recordRender(index, 'a', render(1, 'H:\\Movie\\a.mov'));
    recordRender(index, 'b', render(2, 'H:\\Movie\\b.mov'));
    recordRender(index, 'c', render(3, 'E:\\c.mov'));
    expect(relinkDefaultPath(index)).toBe('H:\\Movie\\dod_highlights.relink.json');
    expect(relinkDefaultPath({})).toBe('dod_highlights.relink.json');
  });
});
