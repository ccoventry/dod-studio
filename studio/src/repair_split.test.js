import { describe, it, expect, vi } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({ repairDemo: vi.fn(), splitDemoAuto: vi.fn() }));
vi.mock('./repair_status.js', () => ({ noteRepairFailed: vi.fn(), noteRepairResult: vi.fn() }));
vi.mock('./split_status.js', () => ({ splitStatus: { forget: vi.fn() } }));

import { REPAIR_SHARE, repairStepView, splitStepView, repairThenSplit, repairSplitDoneText } from './repair_split.js';
import { repairDemo, splitDemoAuto } from './ipc_bridge.js';
import { noteRepairFailed, noteRepairResult } from './repair_status.js';
import { splitStatus } from './split_status.js';

describe('Repair & Split\'s one bar (#15)', () => {
  it('runs the repair over the first share, saying which step it is on', () => {
    expect(repairStepView({ step: 'reading', fraction: 0.5 })).toEqual({ pct: 25, text: 'Repairing: Reading the recording… 50%' });
    expect(repairStepView(null).pct).toBe(0);
  });

  it('runs the split over the rest', () => {
    expect(splitStepView({ fraction: 0, stage: 'reading' }).pct).toBe(REPAIR_SHARE);
    expect(splitStepView({ fraction: 1, stage: 'checking', map: 'dod_anzio', part: 1, parts: 1 }))
      .toEqual({ pct: 100, text: 'Splitting the repaired demo: Checking dod_anzio… 100%' });
  });
});

// What the repair came to is remembered for Highlight Details (#1974).
describe('Repair & Split remembers what its repair came to', () => {
  it('remembers a repair that threw as failed, and still throws, splitting nothing', async () => {
    const err = new Error('the demo start does not read');
    repairDemo.mockRejectedValueOnce(err);
    await expect(repairThenSplit('C:/demos/a.dem')).rejects.toBe(err);
    expect(noteRepairFailed).toHaveBeenCalledWith('C:/demos/a.dem', err);
    expect(noteRepairResult).not.toHaveBeenCalled();
    expect(splitDemoAuto).not.toHaveBeenCalled();
  });

  it('remembers a refused repair', async () => {
    const result = { verdict: 'refused', reasons: ['x'], holes: [] };
    repairDemo.mockResolvedValueOnce(result);
    expect(await repairThenSplit('C:/demos/b.dem')).toEqual({ result, written: null, already: [], cutShort: [], leftOut: [] });
    expect(noteRepairResult).toHaveBeenCalledWith('C:/demos/b.dem', result);
  });
});

// Highlight Details asks "Already split" again then (part of #2273).
describe('Repair & Split drops the old "Already split" answer', () => {
  const result = { verdict: 'repaired', written: 'C:/demos/d_repaired.dem', holes: [], ends_at_last_hole: false };

  it('once its split ended, not at the end of its repair', async () => {
    splitStatus.forget.mockClear();
    repairDemo.mockResolvedValueOnce(result);
    splitDemoAuto.mockImplementationOnce(async () => {
      expect(splitStatus.forget).not.toHaveBeenCalled();
      return { written: [], left_out: [], cancelled: false };
    });
    await repairThenSplit('C:/demos/d.dem');
    expect(splitStatus.forget.mock.calls).toEqual([['C:/demos/d.dem']]);
  });

  it('also when the split failed partway, and not when nothing was split', async () => {
    splitStatus.forget.mockClear();
    repairDemo.mockResolvedValueOnce({ verdict: 'refused', reasons: ['x'], holes: [] });
    await repairThenSplit('C:/demos/d.dem');
    expect(splitStatus.forget).not.toHaveBeenCalled();
    repairDemo.mockResolvedValueOnce(result);
    splitDemoAuto.mockRejectedValueOnce('disk full');
    await expect(repairThenSplit('C:/demos/d.dem')).rejects.toBe('disk full');
    expect(splitStatus.forget).toHaveBeenCalledTimes(1);
  });
});

// A map the split left out is named, never dropped without a word (#2368).
describe('what a Repair & Split came to', () => {
  const result = { verdict: 'repaired', written: 'C:/demos/c_repaired.dem', holes: [], ends_at_last_hole: true, stall_updates: 0 };
  const piece = (n, map) => ({ index: n - 1, path: `C:/demos/c_repaired_split${n}_${map}.dem`, map, seconds: 600, size_bytes: 1 });

  it('splits the repair and hands back the maps it left out', async () => {
    repairDemo.mockResolvedValueOnce(result);
    const leftOut = [{ index: 1, map: 'dod_railroad2_s9a', seconds: 7 }];
    splitDemoAuto.mockResolvedValueOnce({ written: [piece(1, 'saints2_b2')], left_out: leftOut, cancelled: false });
    const done = await repairThenSplit('C:/demos/c.dem');
    expect(splitDemoAuto).toHaveBeenCalledWith('C:/demos/c_repaired.dem', 60);
    expect(done.written).toEqual([piece(1, 'saints2_b2')]);
    expect(done.leftOut).toEqual(leftOut);
  });

  // A piece an older build's split left is one of the repair's pieces: it
  // comes back with the ones written, in map order, and is named (#2368).
  it('hands back a piece already there with the ones it wrote, in map order', async () => {
    repairDemo.mockResolvedValueOnce(result);
    const already = [piece(1, 'saints2_b2')];
    splitDemoAuto.mockResolvedValueOnce({ written: [piece(2, 'railroad2_s9a')], already, left_out: [], cancelled: false });
    const done = await repairThenSplit('C:/demos/c.dem');
    expect(done.written).toEqual([piece(1, 'saints2_b2'), piece(2, 'railroad2_s9a')]);
    expect(done.already).toEqual(already);
    expect(repairSplitDoneText(result, done.written, done.leftOut, done.already))
      .toBe('Repaired (it ends where the recording breaks) and split into 2 demos: c_repaired_split1_saints2_b2.dem, c_repaired_split2_railroad2_s9a.dem'
        + '; c_repaired_split1_saints2_b2.dem was already there from an earlier split');
  });

  it('hands back and names a cut-short file it wrote again', async () => {
    repairDemo.mockResolvedValueOnce(result);
    const cutShort = [{ path: piece(1, 'saints2_b2').path, kept: null }];
    splitDemoAuto.mockResolvedValueOnce({ written: [piece(1, 'saints2_b2')], already: [], cut_short: cutShort, left_out: [], cancelled: false });
    const done = await repairThenSplit('C:/demos/c.dem');
    expect(done.cutShort).toEqual(cutShort);
    expect(repairSplitDoneText(result, done.written, done.leftOut, done.already, done.cutShort))
      .toBe('Repaired (it ends where the recording breaks) and split into 1 demo: c_repaired_split1_saints2_b2.dem'
        + '; the cut-short c_repaired_split1_saints2_b2.dem from an earlier split went to the Recycle Bin');
  });

  it('names each map left out and where it still is', () => {
    expect(repairSplitDoneText(result, [piece(1, 'saints2_b2')], [{ index: 1, map: 'dod_railroad2_s9a', seconds: 7 }]))
      .toBe('Repaired (it ends where the recording breaks) and split into 1 demo: c_repaired_split1_saints2_b2.dem'
        + '. Left out 1 map under a minute, still in c_repaired.dem: dod_railroad2_s9a (7.0 s).');
  });

  // Part of #2273: a repair with no gap to cut out read "0 gaps cut out",
  // as if nothing was repaired.
  it('says what a repair that cut nothing out did, and counts the gaps of one that did', () => {
    const did = (r) => repairSplitDoneText({ ...result, ...r }, [piece(1, 'saints2_b2')], []).replace(/ and split into.*/, '');
    expect(did({})).toBe('Repaired (it ends where the recording breaks)');
    expect(did({ ends_at_last_hole: false, stall_updates: 16 })).toBe('Repaired (the connection stall in it no longer stops the game)');
    expect(did({ ends_at_last_hole: false })).toBe('Repaired');
    expect(did({ holes: [{}] })).toBe('Repaired (1 gap cut out, and it ends where the recording breaks again)');
    expect(did({ holes: [{}], ends_at_last_hole: false })).toBe('Repaired (1 gap cut out)');
    expect(did({ holes: [{}, {}], ends_at_last_hole: false })).toBe('Repaired (2 gaps cut out)');
  });

  it('says only what it wrote when it wrote every map', () => {
    expect(repairSplitDoneText(result, [piece(1, 'saints2_b2'), piece(2, 'railroad2_s9a')], []))
      .toBe('Repaired (it ends where the recording breaks) and split into 2 demos: c_repaired_split1_saints2_b2.dem, c_repaired_split2_railroad2_s9a.dem');
  });
});
