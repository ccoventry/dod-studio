import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ demoRepairable: vi.fn(), logFrontendEvent: vi.fn() }));

const {
  createRepairableCheck, forgetRepairTry, isUnrepairableDamage, mapsToSplit, noteRepairFailed, noteRepairResult, offersRepair,
  repairErrorText, repairMaps, repairTry, splitDamageReason, REPAIRABLE_KEEP_MS,
} = await import('./repair_status.js');
const { RepairError, repairError } = await import('./repair_error.js');
const { STRINGS } = await import('./strings.js');

const DAMAGED = { path: 'C:/demos/a.dem', damage: { read_up_to_secs: 507.4, bytes_unread: 1, reason: 'x' } };
const WHOLE = { path: 'C:/demos/b.dem', damage: null };

/** A checker over `answers` (one per call, in order: a boolean stands for
 *  `{ repairable, maps: [] }`), a clock and a log. */
function checker(...answers) {
  const clock = { ms: 0 };
  const log = vi.fn();
  const ask = vi.fn(() => {
    const next = answers.shift();
    if (next instanceof Error) return Promise.reject(next);
    return Promise.resolve(typeof next === 'boolean' ? { repairable: next, maps: [] } : next);
  });
  return { clock, ask, log, status: createRepairableCheck({ ask, now: () => clock.ms, log }) };
}

describe('offersRepair', () => {
  it('offers Repair on a damaged demo the repair can fix', () => {
    expect(offersRepair(DAMAGED, true)).toBe(true);
  });

  it('keeps offering Repair while the answer is unknown or the check failed', () => {
    expect(offersRepair(DAMAGED, null)).toBe(true);
  });

  it('offers no Repair when the repair has nothing to cut out', () => {
    expect(offersRepair(DAMAGED, false)).toBe(false);
  });

  it('never offers Repair on a whole demo, whatever the answer', () => {
    expect(offersRepair(WHOLE, true)).toBe(false);
  });
});

describe('splitDamageReason', () => {
  it('says "Repair it first" while Repair is offered, the answer known or not', () => {
    expect(splitDamageReason(DAMAGED, true)).toBe(STRINGS.REPAIR.SPLIT_NEEDS_REPAIR);
    expect(splitDamageReason(DAMAGED, null)).toBe(STRINGS.REPAIR.SPLIT_NEEDS_REPAIR);
  });

  it('still greys Split out when Repair has nothing to cut, saying why', () => {
    expect(splitDamageReason(DAMAGED, false)).toBe(STRINGS.REPAIR.SPLIT_DAMAGE_CANNOT_REPAIR);
  });

  it("leaves a whole demo's Split alone", () => {
    expect(splitDamageReason(WHOLE, null)).toBeNull();
    expect(splitDamageReason(WHOLE, false)).toBeNull();
  });
});

describe('isUnrepairableDamage', () => {
  it('is true only for a damaged demo the repair has nothing to cut out of', () => {
    expect(isUnrepairableDamage(DAMAGED, false)).toBe(true);
    expect(isUnrepairableDamage(DAMAGED, null)).toBe(false);
    expect(isUnrepairableDamage(DAMAGED, true)).toBe(false);
    expect(isUnrepairableDamage(WHOLE, false)).toBe(false);
  });
});

describe('createRepairableCheck', () => {
  it('asks the backend once and reuses the answer while it is fresh', async () => {
    const { ask, clock, status } = checker(true);
    expect(await status.check(DAMAGED.path)).toBe(true);
    clock.ms = REPAIRABLE_KEEP_MS - 1;
    expect(await status.check(DAMAGED.path)).toBe(true);
    expect(ask).toHaveBeenCalledTimes(1);
    expect(status.last(DAMAGED.path)).toBe(true);
  });

  it('shares one call between the queue row and the Split button asking at once', async () => {
    const { ask, status } = checker(false);
    const [one, two] = await Promise.all([status.check(DAMAGED.path), status.check(DAMAGED.path)]);
    expect([one, two]).toEqual([false, false]);
    expect(ask).toHaveBeenCalledTimes(1);
  });

  it('answers null when the file cannot be read, so Repair stays offered', async () => {
    const { status } = checker(new Error('cannot read the file'));
    expect(await status.check(DAMAGED.path)).toBeNull();
    expect(status.last(DAMAGED.path)).toBeNull();
  });

  it('treats a missing answer as unknown, not as unrepairable', async () => {
    const { status } = checker(undefined);
    expect(await status.check(DAMAGED.path)).toBeNull();
  });

  it('logs a demo found unrepairable once, however often it is asked', async () => {
    const { clock, log, status } = checker(false, false);
    await status.check(DAMAGED.path);
    clock.ms = REPAIRABLE_KEEP_MS;
    await status.check(DAMAGED.path);
    expect(log).toHaveBeenCalledTimes(1);
    expect(log.mock.calls[0][0]).toContain(DAMAGED.path);
  });
});

describe('repairMaps', () => {
  it("takes the scan's maps when it found more than the analyzer, whose list stops at the damage", () => {
    expect(repairMaps(['dod_anzio'], ['dod_anzio', 'pandemic_aim', 'dod_thunder2_b5a']))
      .toEqual(['dod_anzio', 'pandemic_aim', 'dod_thunder2_b5a']);
  });

  it("keeps the demo's own list while the scan is unknown, failed or found no more", () => {
    expect(repairMaps(['dod_anzio'], null)).toEqual(['dod_anzio']);
    expect(repairMaps(['dod_anzio', 'dod_flash'], ['dod_anzio'])).toEqual(['dod_anzio', 'dod_flash']);
    expect(repairMaps(undefined, null)).toEqual([]);
  });
});

describe('checkMaps', () => {
  const THREE = ['dod_anzio', 'pandemic_aim', 'dod_thunder2_b5a'];

  it('answers the maps from the same call as the repairable check', async () => {
    const { ask, status } = checker({ repairable: true, maps: THREE });
    const [maps, repairable] = await Promise.all([status.checkMaps(DAMAGED.path, ['dod_anzio']), status.check(DAMAGED.path)]);
    expect(maps).toEqual(THREE);
    expect(repairable).toBe(true);
    expect(status.lastMaps(DAMAGED.path)).toEqual(THREE);
    expect(ask).toHaveBeenCalledTimes(1);
  });

  it('logs once per demo when the scan turns one map into several', async () => {
    const { clock, log, status } = checker({ repairable: true, maps: THREE }, { repairable: true, maps: THREE });
    await status.checkMaps(DAMAGED.path, ['dod_anzio']);
    clock.ms = REPAIRABLE_KEEP_MS;
    await status.checkMaps(DAMAGED.path, ['dod_anzio']);
    expect(log).toHaveBeenCalledTimes(1);
    expect(log.mock.calls[0][0]).toContain('Repair & Split');
  });

  it('logs nothing when it changes nothing offered', async () => {
    const { log, status } = checker({ repairable: true, maps: THREE });
    await status.checkMaps(DAMAGED.path, ['dod_anzio', 'pandemic_aim']);
    expect(log).not.toHaveBeenCalled();
  });

  it('answers null when the check fails, and a repair verdict keeps the maps', async () => {
    const failed = checker(new Error('cannot read the file'));
    expect(await failed.status.checkMaps(DAMAGED.path, [])).toBeNull();
    const { status } = checker({ repairable: true, maps: THREE });
    await status.check(DAMAGED.path);
    noteRepairResult(DAMAGED.path, { verdict: 'not_damaged' }, status);
    expect(status.last(DAMAGED.path)).toBe(false);
    expect(status.lastMaps(DAMAGED.path)).toEqual(THREE);
  });
});

describe('lastCutOff', () => {
  it('says a file cut off before its end from the same call, and nothing while unknown (#1983)', async () => {
    const { status } = checker({ repairable: true, maps: [], no_directory: true, cut_at_hole: true });
    expect(status.lastCutOff(DAMAGED.path)).toBe(false);
    await status.check(DAMAGED.path);
    expect(status.lastCutOff(DAMAGED.path)).toBe(true);
    const gap = checker({ repairable: true, maps: [], no_directory: false, cut_at_hole: false });
    await gap.status.check(DAMAGED.path);
    expect(gap.status.lastCutOff(DAMAGED.path)).toBe(false);
  });

  it('is not said of a gap in a file that also lost its directory: the damage is the gap', async () => {
    const both = checker({ repairable: true, maps: [], no_directory: true, cut_at_hole: false });
    await both.status.check(DAMAGED.path);
    expect(both.status.lastCutOff(DAMAGED.path)).toBe(false);
  });

  it('forgets it when a repair finds nothing to repair', async () => {
    const { status } = checker({ repairable: true, maps: [], no_directory: true, cut_at_hole: true, missing_end: true });
    expect(status.lastMissingEnd(DAMAGED.path)).toBe(false);
    await status.check(DAMAGED.path);
    expect(status.lastMissingEnd(DAMAGED.path)).toBe(true);
    noteRepairResult(DAMAGED.path, { verdict: 'not_damaged' }, status);
    expect(status.lastCutOff(DAMAGED.path)).toBe(false);
    expect(status.lastMissingEnd(DAMAGED.path)).toBe(false);
  });
});

describe('mapsToSplit', () => {
  it("asks a damaged demo's \"Already split\" with the scan's maps, any other with its own", async () => {
    const { ask, status } = checker({ repairable: true, maps: ['a', 'b', 'c'] });
    expect(await mapsToSplit(DAMAGED.path, ['a'], true, status)).toEqual(['a', 'b', 'c']);
    expect(await mapsToSplit(WHOLE.path, ['a', 'b'], false, status)).toEqual(['a', 'b']);
    expect(ask).toHaveBeenCalledTimes(1);
  });

  it("falls back to the demo's own maps when the check fails", async () => {
    const { status } = checker(new Error('gone'));
    expect(await mapsToSplit(DAMAGED.path, ['a', 'b'], true, status)).toEqual(['a', 'b']);
  });
});

describe('noteRepairResult', () => {
  it('remembers a "not damaged" verdict as nothing to repair, without asking', () => {
    const { ask, status } = checker();
    noteRepairResult(DAMAGED.path, { verdict: 'not_damaged' }, status);
    expect(status.last(DAMAGED.path)).toBe(false);
    expect(ask).not.toHaveBeenCalled();
  });

  it('finds a "not damaged" verdict under either slash and any case, keeping the maps the scan found', async () => {
    const { ask, status } = checker({ repairable: true, maps: ['a', 'b'] });
    await status.check(DAMAGED.path);
    noteRepairResult('c:\\demos\\A.dem', { verdict: 'not_damaged' }, status);
    expect(status.last(DAMAGED.path)).toBe(false);
    expect(status.lastMaps(DAMAGED.path)).toEqual(['a', 'b']);
    expect(ask.mock.calls).toEqual([[DAMAGED.path]]);
  });

  it('leaves the answer alone for any other verdict', () => {
    const { status } = checker();
    noteRepairResult(DAMAGED.path, { verdict: 'refused' }, status);
    noteRepairResult(DAMAGED.path, { verdict: 'cancelled' }, status);
    expect(status.last(DAMAGED.path)).toBeNull();
  });
});

// What a repair came to, for Highlight Details in place of the offer (#1974).
describe('what the last repair of a demo came to', () => {
  const saved = (over = {}) => ({ verdict: 'repaired', written: 'C:\\demos\\a_repaired.dem', holes: [{}], ends_at_last_hole: false, ...over });

  it('is nothing until a repair is tried', () => {
    expect(checker().status.lastTry(DAMAGED.path)).toBeNull();
  });

  it('keeps a saved repair, with whether it ends at a break past which the rest could not be read', () => {
    expect(repairTry(saved())).toEqual({ verdict: 'repaired', name: 'a_repaired.dem', gaps: 1, endsEarly: false });
    expect(repairTry(saved({ holes: [], ends_at_last_hole: true }))).toEqual({ verdict: 'repaired', name: 'a_repaired.dem', gaps: 0, endsEarly: true });
  });

  it('keeps a refused repair with its reasons', () => {
    const { status } = checker();
    noteRepairResult(DAMAGED.path, { verdict: 'refused', reasons: ['3 entity counts disagree'] }, status);
    expect(status.lastTry(DAMAGED.path)).toEqual({ verdict: 'refused', reasons: ['3 entity counts disagree'] });
  });

  it('keeps a repair that threw as failed, with its error', () => {
    const { status } = checker();
    noteRepairFailed(DAMAGED.path, 'the demo start does not read', status);
    expect(status.lastTry(DAMAGED.path)).toEqual({ verdict: 'failed', error: 'the demo start does not read' });
  });

  it('a cancelled repair leaves what an earlier one came to', () => {
    const { status } = checker();
    noteRepairFailed(DAMAGED.path, 'locked', status);
    noteRepairResult(DAMAGED.path, { verdict: 'cancelled' }, status);
    expect(status.lastTry(DAMAGED.path).verdict).toBe('failed');
  });

  it('finds the path under either slash and any case', () => {
    const { status } = checker();
    noteRepairResult('C:/Demos/A.dem', saved(), status);
    expect(status.lastTry('c:\\demos\\a.dem')?.verdict).toBe('repaired');
  });

  it('remembers nothing for a repair turned away because one of the same demo runs: nothing was tried', () => {
    const { status } = checker();
    noteRepairResult(DAMAGED.path, { verdict: 'refused', reasons: ['3 entity counts disagree'] }, status);
    noteRepairFailed(DAMAGED.path, repairError({ message: 'C:/demos/a.dem is already being repaired', already_running: true }), status);
    expect(status.lastTry(DAMAGED.path)).toEqual({ verdict: 'refused', reasons: ['3 entity counts disagree'] });
    noteRepairFailed(WHOLE.path, repairError({ message: 'C:/demos/b.dem is already being repaired', already_running: true }), status);
    expect(status.lastTry(WHOLE.path)).toBeNull();
  });

  it("keeps a failure's text with the demo's file name for its whole path", () => {
    const { status } = checker();
    noteRepairFailed('C:\\demos\\a.dem', new RepairError('C:\\demos\\a.dem: cannot read the file: access denied', false), status);
    expect(status.lastTry('C:/demos/a.dem')).toEqual({ verdict: 'failed', error: 'a.dem: cannot read the file: access denied' });
    expect(repairErrorText('C:/demos/a.dem', 'C:\\demos\\a.dem: no frames')).toBe('a.dem: no frames');
    expect(repairErrorText('C:/demos/a.dem', 'Background task crashed: x')).toBe('Background task crashed: x');
  });

  it('tells who shows it once a repair that says something new ended, wherever it ran', () => {
    const { status } = checker();
    const heard = [];
    status.onTried(() => heard.push([status.last(DAMAGED.path), status.lastTry(DAMAGED.path)?.verdict ?? null]));
    noteRepairFailed(DAMAGED.path, 'locked', status);
    noteRepairResult(DAMAGED.path, { verdict: 'cancelled' }, status);
    noteRepairResult(DAMAGED.path, saved(), status);
    noteRepairResult(DAMAGED.path, { verdict: 'not_damaged' }, status);
    expect(heard).toEqual([[null, 'failed'], [null, 'repaired'], [false, 'repaired']]);
  });

  it('is forgotten when the queue scans the demo again (#1974)', () => {
    const { status } = checker();
    noteRepairFailed(DAMAGED.path, 'locked', status);
    forgetRepairTry('c:\\demos\\A.dem', status);
    expect(status.lastTry(DAMAGED.path)).toBeNull();
  });
});

// What repair_demo_cmd rejects with (RepairCmdError, demo_repair_manager.rs).
describe('a rejected repair', () => {
  it('reads as its text, as the bare text it was before', () => {
    const err = repairError({ message: 'C:/d/a.dem: no frames', already_running: false });
    expect(`${err}`).toBe('C:/d/a.dem: no frames');
    expect(STRINGS.REPAIR.failed(err)).toBe('Repair failed: C:/d/a.dem: no frames');
    expect(err.alreadyRunning).toBe(false);
  });

  it('passes plain text through as it came', () => {
    expect(repairError('IPC down')).toBe('IPC down');
  });
});
