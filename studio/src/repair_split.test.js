import { describe, it, expect, vi } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', () => ({ repairDemo: vi.fn(), splitDemoAuto: vi.fn() }));
vi.mock('./repair_status.js', () => ({ noteRepairFailed: vi.fn(), noteRepairResult: vi.fn() }));

import { REPAIR_SHARE, repairStepView, splitStepView, repairThenSplit } from './repair_split.js';
import { repairDemo, splitDemoAuto } from './ipc_bridge.js';
import { noteRepairFailed, noteRepairResult } from './repair_status.js';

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
    expect(await repairThenSplit('C:/demos/b.dem')).toEqual({ result, written: null });
    expect(noteRepairResult).toHaveBeenCalledWith('C:/demos/b.dem', result);
  });
});
