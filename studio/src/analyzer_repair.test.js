import { describe, it, expect, vi, beforeEach } from 'vitest';

// The Demo Analyzer's Repair now remembers what its repair came to, for
// Highlight Details (#1974).
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({ repairDemo: vi.fn() }));
vi.mock('./repair_status.js', () => ({ noteRepairFailed: vi.fn(), noteRepairResult: vi.fn() }));
vi.mock('./repair_split.js', () => ({ repairThenSplit: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

import { repairAnalyzedDemo, repairSplitAnalyzedDemo } from './analyzer_repair.js';
import { repairDemo } from './ipc_bridge.js';
import { demoJobOf, isRepairedOutside } from './queue_demo_jobs.js';
import { repairThenSplit } from './repair_split.js';
import { noteRepairFailed, noteRepairResult } from './repair_status.js';

const app = () => ({ relistFolderOf: vi.fn(), open: vi.fn() });

describe("the Demo Analyzer's Repair now", () => {
  beforeEach(() => vi.clearAllMocks());

  it('remembers a repair that threw as failed, and still throws', async () => {
    const err = new Error('the demo start does not read');
    repairDemo.mockRejectedValueOnce(err);
    const a = app();
    await expect(repairAnalyzedDemo('C:/demos/a.dem', vi.fn(), a)).rejects.toBe(err);
    expect(noteRepairFailed).toHaveBeenCalledWith('C:/demos/a.dem', err);
    expect(noteRepairResult).not.toHaveBeenCalled();
    expect(a.open).not.toHaveBeenCalled();
  });

  it('remembers a refused repair', async () => {
    const result = { verdict: 'refused', reasons: ['x'], holes: [] };
    repairDemo.mockResolvedValueOnce(result);
    await repairAnalyzedDemo('C:/demos/b.dem', vi.fn(), app());
    expect(noteRepairResult).toHaveBeenCalledWith('C:/demos/b.dem', result);
    expect(noteRepairFailed).not.toHaveBeenCalled();
  });
});

describe("the Demo Analyzer's Repair & Split", () => {
  it('is known to the queue until it ends, but is no job of the row', async () => {
    let fail;
    repairThenSplit.mockReturnValueOnce(new Promise((_, reject) => { fail = reject; }));
    const done = repairSplitAnalyzedDemo('C:\\demos\\a.dem', vi.fn(), app());
    const demo = { path: 'c:/demos/A.dem' };
    expect(isRepairedOutside(demo)).toBe(true);
    expect(demoJobOf(demo)).toBeNull();
    const err = new Error('locked');
    fail(err);
    await expect(done).rejects.toBe(err);
    expect(isRepairedOutside(demo)).toBe(false);
  });
});
