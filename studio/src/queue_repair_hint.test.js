import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), demoRepairable: vi.fn(), demoSplitStatus: vi.fn() }));

// Just enough of an element for the hint's buttons.
function fakeElement() {
  return {
    children: [], dataset: {}, hidden: false, title: '', textContent: '', className: '',
    append(...nodes) { this.children.push(...nodes); },
    addEventListener() {},
    querySelectorAll() { return []; },
  };
}
globalThis.document = { createElement: () => fakeElement() };

const { damagedRepairHint, startRepair, runRepairJob, repairJobFor, isRepairing, repairJobsEnded, repairEndedSince } = await import('./queue_repair_hint.js');
const { JOB } = await import('./queue_multimap.js');
const { logFrontendEvent } = await import('./ipc_bridge.js');
const { STRINGS } = await import('./strings.js');

const R = STRINGS.REPAIR;
const pending = () => new Promise(() => {});
const status = { last: () => null, check: pending };
// The repair check's answer already in: repairable, cut off or not.
const repairable = (cutOff, missingEnd) => ({ last: () => true, lastMaps: () => null, lastCutOff: () => cutOff, lastMissingEnd: () => missingEnd, checkMaps: pending });

function hint(path, cutOff, missingEnd = false) {
  const offers = [];
  const demo = { path, damage: { read_up_to_secs: 410.2 }, signon_maps: ['dod_anzio'] };
  const el = damagedRepairHint(demo, { repair: vi.fn() }, { status, repairable: repairable(cutOff, missingEnd), onOffer: (o) => offers.push(o) });
  return { el, offers };
}

describe('damagedRepairHint', () => {
  it("titles a cut-off demo's Repair as one that plays up to the cut, and tells the text around it (#1983)", () => {
    const { el, offers } = hint('C:/demos/cut.dem', true);
    expect(el.hidden).toBe(false);
    expect(el.children[0].title).toBe(R.queueButtonTitleCutOff('6:50'));
    expect(offers).toEqual(['cut_off']);
  });

  it('says the end of the recording is missing when a fuller copy existed', () => {
    const { el, offers } = hint('C:/demos/short.dem', true, true);
    expect(el.children[0].title).toBe(R.queueButtonTitleCutOff('6:50', true));
    expect(offers).toEqual(['missing_end']);
  });

  it('keeps the gap wording for a demo with a gap', () => {
    const { el, offers } = hint('C:/demos/gap.dem', false);
    expect(el.children[0].title).toBe(R.queueButtonTitle('6:50'));
    expect(offers).toEqual(['offered']);
  });
});

describe('startRepair, Repair all over the row job runner (#2065 on #1983)', () => {
  it("gives each handler answer's JOB outcome", async () => {
    expect(await startRepair({ path: 'C:/d/a.dem' }, async () => true)).toBe(JOB.DONE);
    expect(await startRepair({ path: 'C:/d/a.dem' }, async () => false)).toBe(JOB.FAILED);
    expect(await startRepair({ path: 'C:/d/a.dem' }, async () => 'cancelled')).toBe(JOB.CANCELLED);
  });

  it('calls a throw FAILED, logs it once and leaves no job running', async () => {
    logFrontendEvent.mockClear();
    expect(await startRepair({ path: 'C:/d/t.dem' }, async () => { throw new Error('x'); })).toBe(JOB.FAILED);
    expect(logFrontendEvent).toHaveBeenCalledTimes(1);
    expect(isRepairing('C:/d/t.dem')).toBe(false);
  });

  it("is BUSY and starts nothing while a row's job runs for the path", async () => {
    let open;
    const gate = new Promise((r) => { open = r; });
    const rowJob = runRepairJob({ path: 'C:/d/b.dem' }, async () => { await gate; return true; });
    const second = vi.fn();
    expect(await startRepair({ path: 'C:/d/b.dem' }, second)).toBe(JOB.BUSY);
    expect(second).not.toHaveBeenCalled();
    open();
    await rowJob;
  });

  it('is the job Repair first finds and waits on: kind repair, resolving to the copy', async () => {
    let open;
    const gate = new Promise((r) => { open = r; });
    const all = startRepair({ path: 'C:/d/c.dem' }, async () => { await gate; return 'C:/d/c_repaired.dem'; });
    const job = repairJobFor('C:/d/c.dem');
    expect(job.kind).toBe('repair');
    open();
    expect(await job.promise).toBe('C:/d/c_repaired.dem');
    expect(await all).toBe(JOB.DONE);
    expect(repairJobFor('C:/d/c.dem')).toBe(null);
  });
});

describe('repairEndedSince, the job that ended after a point (#2046)', () => {
  it('gives the kind and result of a job that ended after the count, nothing before it, and nothing once a new job starts', async () => {
    const before = repairJobsEnded();
    expect(repairEndedSince('C:/d/e.dem', before)).toBe(null);
    await runRepairJob({ path: 'C:/d/e.dem' }, async () => 'copy', null, 'repairSplit');
    expect(repairEndedSince('C:/d/E.dem', before)).toEqual({ kind: 'repairSplit', result: 'copy' });
    expect(repairEndedSince('C:/d/e.dem', repairJobsEnded())).toBe(null);
    let release;
    const job = runRepairJob({ path: 'C:/d/e.dem' }, () => new Promise((r) => { release = r; }));
    expect(repairEndedSince('C:/d/e.dem', before)).toBe(null);
    release(false);
    await job;
    expect(repairEndedSince('C:/d/e.dem', before)).toEqual({ kind: 'repair', result: false });
  });

  it('gives a null result for a job that threw', async () => {
    const before = repairJobsEnded();
    await runRepairJob({ path: 'C:/d/f.dem' }, async () => { throw new Error('x'); }).catch(() => { /* the throw is the point: the job ends with a null result */ });
    expect(repairEndedSince('C:/d/f.dem', before)).toEqual({ kind: 'repair', result: null });
  });
});
