import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), demoRepairable: vi.fn(), demoSplitStatus: vi.fn(), filesExist: vi.fn() }));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));

// Just enough of an element for the hint's buttons: children, siblings
// (`after`) and clicks.
function fakeElement() {
  const el = {
    children: [], dataset: {}, hidden: false, title: '', textContent: '', className: '', parent: null, listeners: {},
    append(...nodes) { nodes.forEach((n) => { n.parent = el; }); el.children.push(...nodes); },
    after(node) {
      node.parent = el.parent;
      el.parent.children.splice(el.parent.children.indexOf(el) + 1, 0, node);
    },
    addEventListener(type, fn) { el.listeners[type] = fn; },
    click() { el.listeners.click?.({ stopPropagation() {} }); },
    querySelectorAll() { return []; },
  };
  return el;
}
globalThis.document = { createElement: () => fakeElement() };

const { damagedRepairHint, stalledRepairHint, startRepair, runRepairJob, repairJobFor, isRepairing, repairJobsEnded, repairEndedSince } = await import('./queue_repair_hint.js');
const { JOB, multiMapHint, startSplit, isSplitting } = await import('./queue_multimap.js');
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
  const missing = [];
  const el = damagedRepairHint(demo, { repair: vi.fn() }, { status, repairable: repairable(cutOff, missingEnd), onOffer: (o, _tried, m) => { offers.push(o); missing.push(m); } });
  return { el, offers, missing };
}

describe('damagedRepairHint', () => {
  it("titles a cut-off demo's Repair as one that plays up to the cut, and tells the text around it (#1983)", () => {
    const { el, offers } = hint('C:/demos/cut.dem', true);
    expect(el.hidden).toBe(false);
    expect(el.children[0].title).toBe(R.queueButtonTitleCutOff('6:50'));
    expect(offers).toEqual(['cut_off']);
  });

  it('says the end of the recording is missing when a fuller copy existed', () => {
    const { el, offers, missing } = hint('C:/demos/short.dem', true, true);
    expect(el.children[0].title).toBe(R.queueButtonTitleCutOff('6:50', true));
    expect([offers, missing]).toEqual([['cut_off'], [true]]);
    // A gap ahead of the cut: Repair may still recover what lies between.
    const gap = hint('C:/demos/gap_short.dem', false, true);
    expect(gap.el.children[0].title).toBe(R.queueButtonTitle('6:50', true));
    expect([gap.offers, gap.missing]).toEqual([['offered'], [true]]);
  });

  it('keeps the gap wording for a demo with a gap', () => {
    const { el, offers } = hint('C:/demos/gap.dem', false);
    expect(el.children[0].title).toBe(R.queueButtonTitle('6:50'));
    expect(offers).toEqual(['offered']);
  });
});

describe('damagedRepairHint, Add its repair (#1735)', () => {
  const COPY = 'C:/demos/kept_repaired.dem';
  const keptDemo = { path: 'C:/demos/kept.dem', damage: { read_up_to_secs: 410.2 }, signon_maps: ['dod_anzio'] };
  const copyOf = (answer) => ({ last: () => answer, check: vi.fn(() => Promise.resolve(answer)) });

  it('offers Add its repair when a repair is saved next to the demo, naming it', () => {
    const el = damagedRepairHint(keptDemo, { repair: vi.fn(), addRepair: vi.fn() }, { status, repairable: repairable(false), copy: copyOf(COPY) });
    const add = el.children.find((c) => c.textContent === R.QUEUE_ADD_REPAIR_BUTTON);
    expect(add.hidden).toBe(false);
    expect(add.title).toBe(R.queueAddRepairTitle('kept_repaired.dem'));
  });

  it('hides it when no repair is saved there, and leaves it out when no handler is wired', async () => {
    const copy = copyOf(null);
    const el = damagedRepairHint(keptDemo, { repair: vi.fn(), addRepair: vi.fn() }, { status, repairable: repairable(false), copy });
    await Promise.resolve();
    expect(copy.check).toHaveBeenCalledWith('C:/demos/kept.dem');
    expect(el.children.find((c) => c.textContent === R.QUEUE_ADD_REPAIR_BUTTON).hidden).toBe(true);
    const unwired = damagedRepairHint(keptDemo, { repair: vi.fn() }, { status, repairable: repairable(false), copy: copyOf(COPY) });
    expect(unwired.children.some((c) => c.textContent === R.QUEUE_ADD_REPAIR_BUTTON)).toBe(false);
  });
});

describe('stalledRepairHint, Add its repair for a connection stall (#1735, #2297)', () => {
  const COPY = 'C:/demos/stalled_repaired.dem';
  const stalled = { path: 'C:/demos/stalled.dem', stall_stop_secs: 335.5, damage: null, signon_maps: ['dod_anzio'] };
  const copyOf = (answer) => ({ last: () => answer, check: vi.fn(() => Promise.resolve(answer)) });

  it('shows Add its repair alone while a repair is saved next to the demo, and runs the handler with that file', async () => {
    const addRepair = vi.fn(async () => true);
    const el = stalledRepairHint(stalled, { repair: vi.fn(), addRepair }, { copy: copyOf(COPY) });
    expect(el.hidden).toBe(false);
    expect(el.children.map((c) => c.textContent)).toEqual([R.QUEUE_ADD_REPAIR_BUTTON]);
    expect(el.children[0].title).toBe(R.queueAddRepairTitle('stalled_repaired.dem'));
    el.children[0].click();
    expect(isRepairing(stalled.path)).toBe(true);
    await vi.waitFor(() => expect(addRepair).toHaveBeenCalledWith(stalled, COPY, expect.any(Function)));
    await vi.waitFor(() => expect(isRepairing(stalled.path)).toBe(false));
  });

  it('shows once a repair job of the demo ends with its copy saved but not added', async () => {
    let saved = null;
    const copy = { last: () => saved, check: async () => saved };
    const el = stalledRepairHint({ ...stalled, path: 'C:/demos/stalled2.dem' }, { repair: vi.fn(), addRepair: vi.fn() }, { copy });
    expect(el.hidden).toBe(true);
    await runRepairJob({ path: 'C:/demos/stalled2.dem' }, async () => { saved = COPY; return true; });
    await vi.waitFor(() => expect(el.hidden).toBe(false));
  });

  it('is for a demo with a stall and no damage only', () => {
    const handlers = { repair: vi.fn(), addRepair: vi.fn() };
    expect(stalledRepairHint({ path: 'C:/demos/fine.dem' }, handlers, { copy: copyOf(COPY) })).toBeNull();
    expect(stalledRepairHint({ ...stalled, damage: { read_up_to_secs: 1 } }, handlers, { copy: copyOf(COPY) })).toBeNull();
    expect(stalledRepairHint(stalled, { repair: vi.fn() }, { copy: copyOf(COPY) })).toBeNull();
  });
});

describe('damagedRepairHint, Add its maps for a repair split past the damage (#1735)', () => {
  const FILES = ['one_repaired_split1_anzio.dem', 'one_repaired_split2_flash.dem'];
  // Its own scan lists one map; the repair check finds a second past the damage.
  const oneMap = { path: 'C:/demos/one.dem', damage: { read_up_to_secs: 410.2 }, signon_maps: ['dod_anzio'] };
  const scannedTwo = { last: () => true, lastMaps: () => null, lastCutOff: () => false, checkMaps: () => Promise.resolve(['dod_anzio', 'dod_flash']) };
  const splitDone = { last: () => null, check: vi.fn(() => Promise.resolve({ split: true, files: FILES })) };
  const settle = async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); };

  it('shows Add its maps alone once the repair\'s maps are split, and runs the handler with those files', async () => {
    const addPieces = vi.fn(async () => true);
    const el = damagedRepairHint(oneMap, { repair: vi.fn(), repairSplit: vi.fn(), addPieces }, { status: splitDone, repairable: scannedTwo });
    await settle();
    expect(splitDone.check).toHaveBeenCalledWith('C:/demos/one.dem', ['dod_anzio', 'dod_flash']);
    expect(el.hidden).toBe(false);
    const add = el.children.find((c) => c.textContent === STRINGS.WORKSPACE.MULTI_MAP_ADD_PIECES);
    expect(add.hidden).toBe(false);
    expect(add.title).toBe(STRINGS.WORKSPACE.multiMapAddPiecesTitle(FILES));
    expect(el.children.filter((c) => c !== add).every((c) => c.hidden)).toBe(true);
    add.click();
    await settle();
    expect(addPieces).toHaveBeenCalledWith(oneMap, FILES);
  });

  it("offers a kept Repair & Split's _repaired-2 pieces, and not the older _repaired.dem", async () => {
    const { createSplitStatusCheck } = await import('./split_status.js');
    const { createRepairedCopyCheck } = await import('./repaired_copy.js');
    // Every file is there, the older one_repaired.dem too; native finds the
    // later copy's pieces (demo_split_status.rs).
    const names = ['one_repaired-2_split1_anzio.dem', 'one_repaired-2_split2_flash.dem'];
    const status = createSplitStatusCheck({ ask: vi.fn(async () => ({ split: true, files: names })) });
    const copy = createRepairedCopyCheck({ exist: vi.fn(async (paths) => paths.map(() => true)) });
    copy.remember(oneMap.path, 'C:/demos/one_repaired-2.dem');
    const addPieces = vi.fn(async () => true);
    const el = damagedRepairHint(oneMap, { repair: vi.fn(), repairSplit: vi.fn(), addRepair: vi.fn(), addPieces }, { status, repairable: scannedTwo, copy });
    await vi.waitFor(() => expect(el.children.find((c) => c.textContent === STRINGS.WORKSPACE.MULTI_MAP_ADD_PIECES).hidden).toBe(false));
    const add = el.children.find((c) => c.textContent === STRINGS.WORKSPACE.MULTI_MAP_ADD_PIECES);
    expect(el.hidden).toBe(false);
    expect(add.hidden).toBe(false);
    expect(add.title).toBe(STRINGS.WORKSPACE.multiMapAddPiecesTitle(names));
    expect(el.children.find((c) => c.textContent === R.QUEUE_ADD_REPAIR_BUTTON).hidden).toBe(true);
    add.click();
    await settle();
    expect(addPieces).toHaveBeenCalledWith(oneMap, names);
  });

  it('hides the whole hint as before when no Add its maps handler is wired, and leaves it to queue_multimap.js on a two-map row', async () => {
    const el = damagedRepairHint(oneMap, { repair: vi.fn(), repairSplit: vi.fn() }, { status: splitDone, repairable: scannedTwo });
    await settle();
    expect(el.hidden).toBe(true);
    const twoMaps = { ...oneMap, path: 'C:/demos/two.dem', signon_maps: ['dod_anzio', 'dod_flash'] };
    const own = damagedRepairHint(twoMaps, { repair: vi.fn(), repairSplit: vi.fn(), addPieces: vi.fn() }, { status: splitDone, repairable: scannedTwo });
    await settle();
    expect(own.hidden).toBe(true);
    expect(own.children.some((c) => c.textContent === STRINGS.WORKSPACE.MULTI_MAP_ADD_PIECES)).toBe(false);
  });
});

// The queue is redrawn while a Repair & Split's pieces are still being scanned:
// the row's new hint joins the job, and Cancel Scan then keeps the row (#1735).
describe('a hint built while its demo\'s Repair & Split runs', () => {
  const FILES = ['late_repaired_split1_anzio.dem', 'late_repaired_split2_flash.dem'];
  const MAPS = ['dod_anzio', 'dod_flash'];
  // The repair check answered before the job, as it has for any row on show.
  const scannedTwo = { last: () => true, lastMaps: () => MAPS, lastCutOff: () => false, checkMaps: () => Promise.resolve(MAPS) };
  const addPiecesOf = (el) => el.children.find((c) => c.textContent === STRINGS.WORKSPACE.MULTI_MAP_ADD_PIECES);
  const settle = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
  const holdJob = (path) => {
    let end;
    const job = runRepairJob({ path }, () => new Promise((resolve) => { end = resolve; }), null, 'repairSplit');
    return async () => { end(false); await job; await settle(); };
  };

  it('offers Add its maps once the job ends with the row kept, with no redraw', async () => {
    const demo = { path: 'C:/demos/late.dem', damage: { read_up_to_secs: 410.2 }, signon_maps: ['dod_anzio'] };
    const endJob = holdJob(demo.path);
    const split = { last: () => null, check: vi.fn(async () => ({ split: true, files: FILES })) };
    const el = damagedRepairHint(demo, { repair: vi.fn(), repairSplit: vi.fn(), addPieces: vi.fn() }, { status: split, repairable: scannedTwo });
    await settle();
    await endJob();
    expect(addPiecesOf(el).hidden).toBe(false);
    expect(el.children.filter((c) => c !== addPiecesOf(el)).every((c) => c.hidden)).toBe(true);
  });

  it('asks again what is split next to it when the job ends, whatever it heard before', async () => {
    const demo = { path: 'C:/demos/late_again.dem', damage: { read_up_to_secs: 410.2 }, signon_maps: ['dod_anzio'] };
    let answer = { split: false, files: [] };
    const split = { last: () => null, check: vi.fn(async () => answer) };
    const el = damagedRepairHint(demo, { repair: vi.fn(), repairSplit: vi.fn(), addPieces: vi.fn() }, { status: split, repairable: scannedTwo });
    await settle();
    expect(addPiecesOf(el).hidden).toBe(true);
    const endJob = holdJob(demo.path);
    answer = { split: true, files: FILES };
    await endJob();
    expect(addPiecesOf(el).hidden).toBe(false);
  });

  it('has a two-map row\'s "Already split" note ask again too, which offers Add its maps there', async () => {
    const demo = { path: 'C:/demos/late_two.dem', damage: { read_up_to_secs: 410.2 }, signon_maps: MAPS };
    let answer = { split: false, files: [] };
    const split = { last: () => null, check: vi.fn(async () => answer) };
    const el = multiMapHint(demo, vi.fn(), { status: split, repairable: scannedTwo, onAddPieces: vi.fn() });
    await settle();
    expect(addPiecesOf(el).hidden).toBe(true);
    const endJob = holdJob(demo.path);
    answer = { split: true, files: FILES };
    await endJob();
    expect(addPiecesOf(el).hidden).toBe(false);
  });
});

describe('a repair and Add its maps of one demo never run at once (#1735)', () => {
  it('starts no repair while a split job runs for the path, logs why and resolves false', async () => {
    let finish;
    const adding = startSplit({ path: 'C:/d/s.dem' }, () => new Promise((resolve) => { finish = resolve; }));
    expect(isSplitting('C:/d/s.dem')).toBe(true);
    const run = vi.fn();
    logFrontendEvent.mockClear();
    expect(await runRepairJob({ path: 'C:/d/s.dem' }, run)).toBe(false);
    expect(run).not.toHaveBeenCalled();
    expect(isRepairing('C:/d/s.dem')).toBe(false);
    expect(logFrontendEvent).toHaveBeenCalledWith(R.queueRepairBusySplitLog('s.dem'));
    expect(await startRepair({ path: 'C:/d/s.dem' }, run)).toBe(JOB.BUSY);
    finish(true);
    await adding;
  });
});

// The text around the hint waits for the check, and hears what a try came to (#1974).
describe('damagedRepairHint before the check answers, and after a try', () => {
  const demo = (path) => ({ path, damage: { read_up_to_secs: 300.4 }, signon_maps: ['dod_anzio'] });

  it("says 'checking' until the check answers, then what it offers", async () => {
    let answer;
    const asked = new Promise((r) => { answer = r; });
    let known = null;
    const check = { last: () => known, lastMaps: () => null, lastCutOff: () => false, checkMaps: () => asked };
    const offers = [];
    damagedRepairHint(demo('C:/demos/wait.dem'), { repair: vi.fn() }, { status, repairable: check, onOffer: (o) => offers.push(o) });
    expect(offers).toEqual(['checking']);
    known = true;
    answer(null);
    await asked;
    await Promise.resolve();
    expect(offers).toEqual(['checking', 'offered']);
  });

  it('offers Repair when the check fails, as before the answer', async () => {
    const check = { last: () => null, lastMaps: () => null, lastCutOff: () => false, checkMaps: () => Promise.resolve(null) };
    const offers = [];
    damagedRepairHint(demo('C:/demos/fail.dem'), { repair: vi.fn() }, { status, repairable: check, onOffer: (o) => offers.push(o) });
    await Promise.resolve();
    await Promise.resolve();
    expect(offers).toEqual(['checking', 'offered']);
  });

  it('passes on what the last repair of the demo came to', () => {
    const tried = { verdict: 'failed', error: 'locked' };
    const check = { ...repairable(false), lastTry: () => tried };
    const heard = [];
    damagedRepairHint(demo('C:/demos/tried.dem'), { repair: vi.fn() }, { status, repairable: check, onOffer: (o, t) => heard.push([o, t]) });
    expect(heard).toEqual([['offered', tried]]);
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

  it('has its promise to wait on from its first step, which can ask for the job itself', async () => {
    let waited = null;
    const all = runRepairJob({ path: 'C:/d/first.dem' }, async () => {
      waited = repairJobFor('C:/d/first.dem').promise.then((copy) => `after ${copy}`);
      return 'C:/d/first_repaired.dem';
    });
    expect(await all).toBe('C:/d/first_repaired.dem');
    expect(await waited).toBe('after C:/d/first_repaired.dem');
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
