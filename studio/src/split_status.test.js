import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ demoSplitStatus: vi.fn(), filesExist: vi.fn() }));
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
    // A stem with regex characters, and a name that does not start with it.
    expect(piecesNextTo('C:/demos/a+b (1).dem', ['A+B (1)_split2_flash.dem'])[0].index).toBe(1);
    expect(piecesNextTo('C:/demos/a.dem', ['other_split1_x_split2_flash.dem'])[0].index).toBe(1);
  });

  it('puts a name next to a demo', () => {
    expect(pathNextTo('D:\\x\\m.dem', 'm_repaired.dem')).toBe('D:\\x\\m_repaired.dem');
  });
});

describe('createSplitStatusCheck, the pieces a kept Repair & Split wrote (#1735)', () => {
  const DEMO = 'C:/demos/m.dem';
  const PIECES = ['C:/demos/m_repaired-2_split1_armory.dem', 'C:/demos/m_repaired-2_split2_anzio.dem'];
  const NAMES = ['m_repaired-2_split1_armory.dem', 'm_repaired-2_split2_anzio.dem'];

  it('answers them, split, at once and on every check while they are all there, without asking the backend', async () => {
    const clock = { ms: 0 };
    // The backend looks only at m_repaired.dem's pieces, which are not there.
    const ask = vi.fn(async () => NOT_SPLIT);
    const exist = vi.fn(async (paths) => paths.map(() => true));
    const status = createSplitStatusCheck({ ask, exist, now: () => clock.ms });
    status.rememberPieces(DEMO, PIECES);
    expect(status.last(DEMO)).toEqual({ split: true, files: NAMES });
    clock.ms = RECHECK_AFTER_MS + 1;
    expect(await status.check(DEMO, MAPS)).toEqual({ split: true, files: NAMES });
    expect(exist).toHaveBeenCalledWith(PIECES);
    expect(ask).not.toHaveBeenCalled();
  });

  it('asks the backend once one of them is gone', async () => {
    const clock = { ms: RECHECK_AFTER_MS + 1 };
    const ask = vi.fn(async () => NOT_SPLIT);
    const status = createSplitStatusCheck({ ask, exist: vi.fn(async () => [true, false]), now: () => clock.ms });
    status.rememberPieces(DEMO, PIECES);
    clock.ms += RECHECK_AFTER_MS + 1;
    expect(await status.check(DEMO, MAPS)).toEqual(NOT_SPLIT);
    expect(ask).toHaveBeenCalledWith(DEMO, MAPS);
  });

  it('keeps pieces remembered while a check is under way over that check\'s older answer', async () => {
    let answer;
    const ask = vi.fn().mockReturnValueOnce(new Promise((resolve) => { answer = resolve; })).mockResolvedValue(NOT_SPLIT);
    const status = createSplitStatusCheck({ ask, exist: vi.fn(async (paths) => paths.map(() => true)) });
    const check = status.check(DEMO, MAPS);
    await vi.waitFor(() => expect(ask).toHaveBeenCalled());
    status.rememberPieces(DEMO, PIECES);
    answer(NOT_SPLIT);
    expect(await check).toEqual({ split: true, files: NAMES });
    expect(status.last(DEMO)).toEqual({ split: true, files: NAMES });
  });

  // A row pointed at a file in another folder while its Repair & Split ran
  // (Locate…, an identical copy): Add its maps looks for pieces next to it.
  it('asks the backend when the pieces are not next to the path checked', async () => {
    const clock = { ms: 0 };
    const ask = vi.fn(async () => NOT_SPLIT);
    const exist = vi.fn(async (paths) => paths.map(() => true));
    const status = createSplitStatusCheck({ ask, exist, now: () => clock.ms });
    status.rememberPieces('D:/b/m.dem', ['C:/a/m_repaired-2_split1_x.dem', 'C:/a/m_repaired-2_split2_y.dem']);
    expect(status.last('D:/b/m.dem')).toBeNull();
    clock.ms = RECHECK_AFTER_MS + 1;
    expect(await status.check('D:/b/m.dem', MAPS)).toEqual(NOT_SPLIT);
    expect(ask).toHaveBeenCalledWith('D:/b/m.dem', MAPS);
  });
});
