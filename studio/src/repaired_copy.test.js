import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ filesExist: vi.fn() }));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));

const { createRepairedCopyCheck, repairedCopyPath, RECHECK_AFTER_MS } = await import('./repaired_copy.js');

describe('repairedCopyPath (#1735)', () => {
  it("is <stem>_repaired.dem next to the demo, the first name a repair takes", () => {
    expect(repairedCopyPath('C:\\demos\\match.dem')).toBe('C:\\demos\\match_repaired.dem');
    expect(repairedCopyPath('C:/demos/match.DEM')).toBe('C:/demos/match_repaired.dem');
  });
});

describe('createRepairedCopyCheck (#1735)', () => {
  it("answers the copy's path when it is there, else null, and asks again once its answer is old", async () => {
    const clock = { ms: 0 };
    const exist = vi.fn().mockResolvedValueOnce([true]).mockResolvedValueOnce([false]);
    const copy = createRepairedCopyCheck({ exist, now: () => clock.ms });
    expect(copy.last('C:/d/m.dem')).toBeNull();
    expect(await copy.check('C:/d/m.dem')).toBe('C:/d/m_repaired.dem');
    expect(exist).toHaveBeenCalledWith(['C:/d/m_repaired.dem']);
    expect(copy.last('C:/d/m.dem')).toBe('C:/d/m_repaired.dem');
    clock.ms = RECHECK_AFTER_MS + 1;
    expect(await copy.check('C:/d/m.dem')).toBeNull();
  });

  it('answers null when the backend could not tell', async () => {
    const copy = createRepairedCopyCheck({ exist: vi.fn().mockResolvedValue(null) });
    expect(await copy.check('C:/d/m.dem')).toBeNull();
  });
});
