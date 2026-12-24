import { describe, it, expect } from 'vitest';
import { setRepairTabBusy, isOtherPaneBusy, onRepairTabBusyChange } from './repair_tab_busy.js';

describe('repair tab busy', () => {
  it('tells each pane when the other is busy, and only on a change', () => {
    let calls = 0;
    const stop = onRepairTabBusyChange(() => { calls += 1; });
    setRepairTabBusy('damaged', true);
    expect(isOtherPaneBusy('p47')).toBe(true);
    expect(isOtherPaneBusy('damaged')).toBe(false);
    setRepairTabBusy('damaged', true);
    expect(calls).toBe(1);
    setRepairTabBusy('damaged', false);
    expect(isOtherPaneBusy('p47')).toBe(false);
    expect(calls).toBe(2);
    stop();
    setRepairTabBusy('p47', true);
    expect(calls).toBe(2);
    expect(isOtherPaneBusy('damaged')).toBe(true);
    setRepairTabBusy('p47', false);
  });
});
