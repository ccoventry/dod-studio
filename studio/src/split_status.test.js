import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ demoSplitStatus: vi.fn() }));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));

const { createSplitStatusCheck, isAlreadySplit, RECHECK_AFTER_MS, pathNextTo, piecesNextTo } = await import('./split_status.js');

const SPLIT = { split: true, files: ['a_split1_armory.dem', 'a_split2_anzio.dem'] };
const NOT_SPLIT = { split: false, files: [] };
const MAPS = ['dod_armory', 'dod_anzio'];

/** A checker over `answers` (one per call, in order) and a clock the test moves. */
function checker(...answers) {
  const clock = { ms: 0 };
  const ask = vi.fn(() => {
    const next = answers.shift();
    return next instanceof Error ? Promise.reject(next) : Promise.resolve(next);
  });
  return { clock, ask, status: createSplitStatusCheck({ ask, now: () => clock.ms }) };
}

describe('createSplitStatusCheck', () => {
  it('knows nothing about a demo before its first check', () => {
    const { status } = checker(SPLIT);
    expect(status.last('C:/demos/a.dem')).toBeNull();
  });

  it('asks the backend with the demo and its maps, and remembers the answer', async () => {
    const { ask, status } = checker(SPLIT);
    expect(await status.check('C:/demos/a.dem', MAPS)).toEqual(SPLIT);
    expect(ask).toHaveBeenCalledWith('C:/demos/a.dem', MAPS);
    expect(status.last('C:/demos/a.dem')).toEqual(SPLIT);
  });

  it('reuses a fresh answer, so a queue redraw does not ask again', async () => {
    const { ask, clock, status } = checker(SPLIT);
    await status.check('C:/demos/a.dem', MAPS);
    clock.ms = RECHECK_AFTER_MS - 1;
    expect(await status.check('C:/demos/a.dem', MAPS)).toEqual(SPLIT);
    expect(ask).toHaveBeenCalledTimes(1);
  });

  it('asks again once the answer is old: split pieces deleted since bring the hint back', async () => {
    const { clock, status } = checker(SPLIT, NOT_SPLIT);
    await status.check('C:/demos/a.dem', MAPS);
    clock.ms = RECHECK_AFTER_MS;
    expect(await status.check('C:/demos/a.dem', MAPS)).toEqual(NOT_SPLIT);
    expect(status.last('C:/demos/a.dem')).toEqual(NOT_SPLIT);
  });

  it('shares one call between two checks of the same demo at once', async () => {
    const { ask, status } = checker(SPLIT);
    const [one, two] = await Promise.all([status.check('C:/demos/a.dem', MAPS), status.check('C:/demos/a.dem', MAPS)]);
    expect(one).toEqual(SPLIT);
    expect(two).toEqual(SPLIT);
    expect(ask).toHaveBeenCalledTimes(1);
  });

  it('asks again at once for a demo it was told to forget, and drops the answer of a check under way', async () => {
    const { ask, status } = checker(NOT_SPLIT, NOT_SPLIT, SPLIT);
    await status.check('C:/demos/a.dem', MAPS);
    status.forget('C:/demos/a.dem');
    expect(status.last('C:/demos/a.dem')).toBeNull();
    // Asked before the pieces were written, answered after.
    const early = status.check('C:/demos/a.dem', MAPS);
    status.forget('C:/demos/a.dem');
    const late = status.check('C:/demos/a.dem', MAPS);
    expect(await early).toEqual(NOT_SPLIT);
    expect(await late).toEqual(SPLIT);
    expect(ask).toHaveBeenCalledTimes(3);
    expect(status.last('C:/demos/a.dem')).toEqual(SPLIT);
  });

  it('answers null when the backend fails, and asks again next time', async () => {
    const { ask, status } = checker(new Error('could not read the demo'), SPLIT);
    expect(await status.check('C:/demos/a.dem', MAPS)).toBeNull();
    expect(status.last('C:/demos/a.dem')).toBeNull();
    expect(await status.check('C:/demos/a.dem', MAPS)).toEqual(SPLIT);
    expect(ask).toHaveBeenCalledTimes(2);
  });
});

describe('isAlreadySplit', () => {
  it('is true only for an answer that says split', () => {
    expect(isAlreadySplit(SPLIT)).toBe(true);
    expect(isAlreadySplit(NOT_SPLIT)).toBe(false);
    expect(isAlreadySplit({ split: false, files: ['a_split1_armory.dem'] })).toBe(false);
    expect(isAlreadySplit(null)).toBe(false);
  });
});

describe('piecesNextTo (#1735, Add its maps)', () => {
  it("gives each piece's full path with the demo's separator and its map's place from the _split<N>_ name", () => {
    expect(piecesNextTo('C:\\demos\\a.dem', ['a_split1_armory.dem', 'a_split3_anzio.dem'])).toEqual([
      { path: 'C:\\demos\\a_split1_armory.dem', index: 0 },
      { path: 'C:\\demos\\a_split3_anzio.dem', index: 2 },
    ]);
    expect(piecesNextTo('C:/demos/a.dem', ['a_repaired_split2_anzio.dem'])).toEqual([{ path: 'C:/demos/a_repaired_split2_anzio.dem', index: 1 }]);
  });

  it('leaves the index out for a piece named the way splits did before _split<N>', () => {
    expect(piecesNextTo('C:/demos/a.dem', ['a_dod_armory.dem'])).toEqual([{ path: 'C:/demos/a_dod_armory.dem', index: undefined }]);
    expect(piecesNextTo('C:/demos/a.dem', null)).toEqual([]);
  });

  it("reads the map's place after the demo's own stem, not from a _split<N>_ in the stem itself (#1735)", () => {
    expect(piecesNextTo('C:/demos/m_split1_anzio.dem', ['m_split1_anzio_split1_armory.dem', 'm_split1_anzio_split2_anzio.dem'])
      .map((p) => p.index)).toEqual([0, 1]);
    expect(piecesNextTo('C:/demos/m_split1_anzio.dem', ['m_split1_anzio_repaired_split2_anzio.dem'])[0].index).toBe(1);
    expect(piecesNextTo('C:/demos/m.dem', ['m_repaired-2_split1_my_split5_map.dem'])[0].index).toBe(0);
    // A stem with regex characters, and a name that does not start with it.
    expect(piecesNextTo('C:/demos/a+b (1).dem', ['A+B (1)_split2_flash.dem'])[0].index).toBe(1);
    expect(piecesNextTo('C:/demos/a.dem', ['other_split1_x_split2_flash.dem'])[0].index).toBe(1);
  });

  it('puts a name next to a demo', () => {
    expect(pathNextTo('D:\\x\\m.dem', 'm_repaired.dem')).toBe('D:\\x\\m_repaired.dem');
  });
});
