import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ demosWithoutDirectory: vi.fn(), logFrontendEvent: vi.fn(), demoRepairable: vi.fn(), demoSplitStatus: vi.fn(), cancelDemoRepair: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn() }));

const { confirmCutOffDemos, setCutOffRepair, picksLostByRepair, demoToPreview, cancelCutOffRepairs, copiesInQueue, cutOffStopLine } = await import('./cut_off_demos.js');
const { runRepairJob } = await import('./queue_repair_hint.js');
const { STRINGS } = await import('./strings.js');
const { durationTextMs } = await import('./time_format.js');

const R = STRINGS.REPAIR;
const CUT = 'C:/demos/cut_match.dem';
const CUT2 = 'C:/demos/cut_two.dem';
const WHOLE = 'C:/demos/whole.dem';
// The check's answer for demos cut off by a crash: nothing more to find.
const cutOff = (...paths) => paths.map((path) => ({ path, missing_end: false }));
const QUEUE = [{ path: CUT }, { path: CUT2 }, { path: WHOLE }];

// The options every call shares: the check finds `found`, the user answers
// `answer`, and the clock moves 1.5 s per read.
function run(paths, { found = [CUT], answer = 'anyway', repair = vi.fn(), preview = false, missing = [] } = {}) {
  const confirm = vi.fn().mockResolvedValue(answer);
  const log = vi.fn();
  const onRepair = vi.fn();
  let t = 0;
  const now = () => (t += 1500);
  const result = confirmCutOffDemos(paths, { preview, demos: QUEUE, find: vi.fn().mockResolvedValue(cutOff(...found).map((d) => ({ ...d, missing_end: missing.includes(d.path) }))), confirm, log, repair, onRepair, now });
  return { result, confirm, log, onRepair, repair };
}

describe('confirmCutOffDemos (#1983)', () => {
  it('starts without asking when no demo is cut off, asking the backend once per path', async () => {
    const find = vi.fn().mockResolvedValue([]);
    const confirm = vi.fn();
    const out = await confirmCutOffDemos([WHOLE, WHOLE, null], { find, confirm, log: vi.fn() });
    expect(out.go).toBe(true);
    expect(out.repaired.size).toBe(0);
    expect(find).toHaveBeenCalledWith([WHOLE]);
    expect(confirm).not.toHaveBeenCalled();
  });

  it('offers Repair first or Start anyway, saying it plays up to the cut and repairing is optional', async () => {
    const { result, confirm } = run([WHOLE, CUT], { answer: false });
    expect((await result).go).toBe(false);
    const [message, options] = confirm.mock.calls[0];
    expect(message).toBe(R.cutOffBatchMessage(1));
    expect(message).toBe('It plays up to the cut, so highlights before that capture as usual. Repairing is optional, and makes the demo playable outside DoD Studio too.');
    expect(R.cutOffBatchMessage(2)).toBe('They play up to the cut, so highlights before that capture as usual. Repairing is optional, and makes the demos playable outside DoD Studio too.');
    expect(options.title).toBe('1 demo was cut off before its end');
    expect(options.choices).toEqual([{ id: 'repair', label: 'Repair first' }, { id: 'anyway', label: 'Start anyway' }]);
    expect(options.details).toEqual([{ primary: 'cut_match.dem', secondary: 'Plays up to the cut' }]);
  });

  it('never says the game plays none of it or that its clips come out empty', () => {
    const offers = [R.cutOffBatchMessage(1), R.cutOffBatchMessage(2), R.cutOffBatchMessage(3, 2), R.cutOffPreviewMessage(), R.cutOffPreviewMessage(1), R.CUT_OFF_DETAIL, R.CUT_OFF_DETAIL_MISSING];
    const details = [R.cutOffTitle('6:50'), R.queueButtonTitleCutOff('6:50'), R.detailDamaged('6:50', 'cut_off'), R.detailDamaged('6:50', 'missing_end'), STRINGS.ANALYZER.cutOffDemoNotice('6:50')];
    for (const text of [...offers, ...details]) {
      expect(text).not.toMatch(/none of it|can't play|no frames|always/);
      // Words for someone who doesn't know the file format or the console.
      expect(text).not.toMatch(/directory|viewdemo|playdemo/);
    }
  });

  it('says a new copy can bring back the end a finished recording lost, and Repair cannot', async () => {
    const missing = "so highlights after the cut may be missing. If you can still copy or download the full demo again, that brings them back. Repair can't.";
    const ask = async (found, options) => {
      const { result, confirm } = run(found, { found, answer: false, ...options });
      await result;
      return [confirm.mock.calls[0][0], confirm.mock.calls[0][1].details.map((d) => d.secondary)];
    };
    const [one, oneDetail] = await ask([CUT], { missing: [CUT] });
    expect(one).toBe(`${R.cutOffBatchMessage(1)} The file is missing the end of the recording, ${missing}`);
    expect(oneDetail).toEqual(['Plays up to the cut']);
    const [mixed, mixedDetail] = await ask([CUT, CUT2], { missing: [CUT2] });
    expect(mixed).toBe(`${R.cutOffBatchMessage(2)} 1 of these files is missing the end of the recording, ${missing}`);
    expect(mixedDetail).toEqual(['Plays up to the cut', 'Plays up to the cut, the rest is missing']);
    const [both] = await ask([CUT, CUT2], { missing: [CUT, CUT2] });
    expect(both).toContain('These files are missing the end of the recording, so highlights after the cut may be missing. If you can still copy or download the full demos again');
    const [preview] = await ask([CUT], { missing: [CUT], preview: true });
    expect(preview).toBe(`${R.cutOffPreviewMessage()} The file is missing the end of the recording, ${missing}`);
  });

  it('Start anyway goes ahead with nothing repaired, and logs the answer', async () => {
    const { result, log, repair } = run([CUT]);
    const out = await result;
    expect(out.go).toBe(true);
    expect(out.repaired.size).toBe(0);
    expect(repair).not.toHaveBeenCalled();
    expect(log).toHaveBeenCalledWith('[repair] before a capture batch: cut_match.dem was cut off before its end (plays up to the cut); went ahead anyway');
  });

  it('Repair first repairs each one, with a progress step before each, then goes ahead with the repaired copies', async () => {
    const copy = { path: 'C:/demos/cut_match_repaired.dem' };
    const repair = vi.fn(async (demo) => (demo.path === CUT ? copy : false));
    const { result, log, onRepair } = run([CUT, CUT2, WHOLE], { found: [CUT, CUT2], answer: 'repair', repair });
    const out = await result;
    expect(out.go).toBe(true);
    expect(repair.mock.calls.map(([d]) => d.path)).toEqual([CUT, CUT2]);
    expect(onRepair.mock.calls).toEqual([[0, 2], [1, 2]]);
    expect([...out.repaired]).toEqual([[CUT, copy]]);
    expect(log).toHaveBeenCalledWith('[repair] before a capture batch: cut_match.dem, cut_two.dem were cut off before their end (plays up to the cut); repairing first');
    expect(log).toHaveBeenCalledWith('[repair] before a capture batch: not repaired, captured as it is, up to the cut: cut_two.dem');
    expect(log).toHaveBeenCalledWith(R.cutOffRepairsEndedLog(false, 1, 2, durationTextMs(1500)));
    expect(R.cutOffRepairsEndedLog(false, 1, 2, '2 s')).toBe('[repair] before a capture batch: repaired 1 of 2 cut-off demos in 2 s; going on with the checks');
    expect(out.tried).toBe(true);
  });

  it('a repair that throws (after its row went), or whose copy the scan did not add, maps to no copy', async () => {
    const repair = vi.fn().mockRejectedValueOnce(new Error('scan failed')).mockResolvedValueOnce(true);
    const { result, log } = run([CUT, CUT2], { found: [CUT, CUT2], answer: 'repair', repair });
    const out = await result;
    expect(out.go).toBe(true);
    expect([...out.repaired]).toEqual([[CUT, null], [CUT2, null]]);
    expect(log.mock.calls.some(([l]) => l.includes('not repaired'))).toBe(false);
  });

  it('Repair first runs as the path\'s one repair job: one already running is waited on, not started again', async () => {
    let release;
    const gate = new Promise((r) => { release = r; });
    const copy = { path: 'C:/demos/cut_match_repaired.dem' };
    const rowRepair = vi.fn(async () => { await gate; return copy; });
    // The row's Repair starts first.
    const rowJob = runRepairJob({ path: CUT }, rowRepair);
    const cutOffRepair = vi.fn(async () => false);
    setCutOffRepair(cutOffRepair);
    const confirm = vi.fn().mockResolvedValue('repair');
    // The row's job ends only once Repair first has reached it.
    const out = await confirmCutOffDemos([CUT], { demos: QUEUE, find: vi.fn().mockResolvedValue(cutOff(CUT)), confirm, log: vi.fn(), onRepair: () => release() });
    expect(await rowJob).toBe(copy);
    expect(rowRepair).toHaveBeenCalledTimes(1);
    expect(cutOffRepair).not.toHaveBeenCalled();
    expect([...out.repaired]).toEqual([[CUT, copy]]);
    // Once it ended, Repair first starts its own job with the row's handler.
    await confirmCutOffDemos([CUT], { demos: QUEUE, find: vi.fn().mockResolvedValue(cutOff(CUT)), confirm, log: vi.fn() });
    expect(cutOffRepair).toHaveBeenCalledTimes(1);
    expect(cutOffRepair.mock.calls[0][0].path).toBe(CUT);
    expect(typeof cutOffRepair.mock.calls[0][1]).toBe('function');
    setCutOffRepair(null);
  });

  it('asks in preview words', async () => {
    const { result, confirm, log } = run([CUT], { preview: true });
    expect((await result).go).toBe(true);
    const [message, options] = confirm.mock.calls[0];
    expect(message).toBe(R.cutOffPreviewMessage());
    expect(message).toBe('It plays up to the cut, so highlights before that preview as usual. Repairing is optional, and makes the demo playable outside DoD Studio too.');
    expect(options.title).toBe(R.CUT_OFF_PREVIEW_TITLE);
    expect(options.choices.map((c) => c.label)).toEqual(['Repair first', 'Launch anyway']);
    expect(log.mock.calls[0][0]).toMatch(/^\[repair\] before a preview: /);
  });

  it('offers only Start anyway when no repair is wired', async () => {
    const confirm = vi.fn().mockResolvedValue('anyway');
    await confirmCutOffDemos([CUT], { find: vi.fn().mockResolvedValue(cutOff(CUT)), confirm, log: vi.fn(), repair: null });
    expect(confirm.mock.calls[0][1].choices.map((c) => c.id)).toEqual(['anyway']);
  });

  it('Cancel during Repair first cancels the repair under way, repairs no further demo and does not go ahead', async () => {
    expect(cancelCutOffRepairs(vi.fn())).toBe(false);
    let release;
    const gate = new Promise((r) => { release = r; });
    const repair = vi.fn(async () => { await gate; return false; });
    const cancel = vi.fn().mockResolvedValue(undefined);
    const { result, log } = run([CUT, CUT2], { found: [CUT, CUT2], answer: 'repair', repair });
    await vi.waitFor(() => expect(repair).toHaveBeenCalledTimes(1));
    expect(cancelCutOffRepairs(cancel)).toBe(true);
    expect(cancelCutOffRepairs(cancel)).toBe(false);
    expect(cancel).toHaveBeenCalledWith(CUT);
    release();
    const out = await result;
    expect(out).toMatchObject({ go: false, tried: true, cancelled: true });
    expect(repair).toHaveBeenCalledTimes(1);
    expect(log).toHaveBeenCalledWith('[repair] before a capture batch: Repair first cancelled after 1.5 s, 0 of 2 cut-off demos repaired; not started');
    expect(cancelCutOffRepairs(cancel)).toBe(false);
    expect(R.cutOffRepairsCancelled(0)).toBe('Not started: Repair first was cancelled.');
    expect(R.cutOffRepairsCancelled(2)).toBe('Not started: Repair first was cancelled. The 2 demos it repaired before that are in the queue in place of the originals.');
  });

  it('takes the result of a repair that ended while the ask was open, and does not repair that demo again (#2046)', async () => {
    const copy = { path: 'C:/demos/cut_match_repaired.dem' };
    const rowRepair = vi.fn(async () => copy);
    const repair = vi.fn(async () => ({ path: 'C:/demos/cut_two_repaired.dem' }));
    // Repair all repairs CUT (start to end) while the ask is open; the answer comes after.
    const confirm = vi.fn(async () => { await runRepairJob({ path: CUT }, rowRepair); return 'repair'; });
    const log = vi.fn();
    const out = await confirmCutOffDemos([CUT, CUT2], { demos: QUEUE, find: vi.fn().mockResolvedValue(cutOff(CUT, CUT2)), confirm, log, repair });
    expect(rowRepair).toHaveBeenCalledTimes(1);
    expect(repair).toHaveBeenCalledTimes(1);
    expect(repair.mock.calls[0][0].path).toBe(CUT2);
    expect(out.go).toBe(true);
    expect([...out.repaired]).toEqual([[CUT, copy], [CUT2, { path: 'C:/demos/cut_two_repaired.dem' }]]);
  });

  it('a Repair & Split that ended while the ask was open stops it, as one it waited on does (#2046)', async () => {
    const confirm = vi.fn(async () => { await runRepairJob({ path: CUT }, async () => true, null, 'repairSplit'); return 'repair'; });
    const repair = vi.fn();
    const out = await confirmCutOffDemos([CUT], { demos: QUEUE, find: vi.fn().mockResolvedValue(cutOff(CUT)), confirm, log: vi.fn(), repair });
    expect(repair).not.toHaveBeenCalled();
    expect(out).toMatchObject({ go: false, tried: true, cancelled: false, split: ['cut_match.dem'] });
  });

  it('a repair that ended before the ask opened is not taken: the demo is repaired as asked (#2046)', async () => {
    await runRepairJob({ path: CUT }, async () => false);
    const repair = vi.fn(async () => ({ path: 'C:/demos/cut_match_repaired.dem' }));
    const confirm = vi.fn().mockResolvedValue('repair');
    const out = await confirmCutOffDemos([CUT], { demos: QUEUE, find: vi.fn().mockResolvedValue(cutOff(CUT)), confirm, log: vi.fn(), repair });
    expect(repair).toHaveBeenCalledTimes(1);
    expect(out.go).toBe(true);
  });

  it('stops, saying so, when the row job it waited on was a Repair & Split: the demo is its pieces now', async () => {
    let release;
    const gate = new Promise((r) => { release = r; });
    const rowJob = runRepairJob({ path: CUT }, async () => { await gate; return true; }, null, 'repairSplit');
    const repair = vi.fn();
    const confirm = vi.fn().mockResolvedValue('repair');
    const log = vi.fn();
    const out = await confirmCutOffDemos([CUT], { demos: QUEUE, find: vi.fn().mockResolvedValue(cutOff(CUT)), confirm, log, repair, onRepair: () => release() });
    await rowJob;
    expect(repair).not.toHaveBeenCalled();
    expect(out).toMatchObject({ go: false, tried: true, cancelled: false, split: ['cut_match.dem'] });
    expect(out.repaired.size).toBe(0);
    expect(R.cutOffSplitWhileWaiting(['cut_match.dem'], false)).toBe('Not started: cut_match.dem was repaired and split while this waited. Check the queue and start again.');
    expect(log).toHaveBeenCalledWith(`[repair] before a capture batch: ${R.cutOffSplitWhileWaiting(['cut_match.dem'], false)}`);
    // Not "going on with the checks": it stops.
    expect(log.mock.calls.some(([l]) => l.includes('going on with the checks'))).toBe(false);
    expect(R.cutOffSplitWhileWaiting(['a.dem', 'b.dem'], true)).toBe('Not launched: a.dem, b.dem were repaired and split while this waited. Check the queue and launch again.');
  });

  it('Cancel while Repair first waits on a repair the row started only stops the wait: that repair goes on', async () => {
    let release;
    const gate = new Promise((r) => { release = r; });
    const copy = { path: 'C:/demos/cut_match_repaired.dem' };
    const rowJob = runRepairJob({ path: CUT }, async () => { await gate; return copy; });
    const repair = vi.fn();
    const cancel = vi.fn().mockResolvedValue(undefined);
    const { result, log, onRepair } = run([CUT, CUT2], { found: [CUT, CUT2], answer: 'repair', repair });
    await vi.waitFor(() => expect(onRepair).toHaveBeenCalledTimes(1));
    expect(cancelCutOffRepairs(cancel)).toBe(true);
    const out = await result;
    expect(cancel).not.toHaveBeenCalled();
    expect(repair).not.toHaveBeenCalled();
    expect(out).toMatchObject({ go: false, cancelled: true });
    expect(log).toHaveBeenCalledWith("[repair] before a capture batch: stopped waiting on cut_match.dem's repair, started from its row, which goes on");
    release();
    expect(await rowJob).toBe(copy);
  });

  it('two Repair firsts at once: the first ending leaves the second cancellable; a preview\'s is not the batch\'s to cancel', async () => {
    const gates = {};
    const repair = vi.fn((demo) => new Promise((r) => { gates[demo.path] = r; }));
    const first = run([CUT], { found: [CUT], answer: 'repair', repair });
    const second = run([CUT2], { found: [CUT2], answer: 'repair', repair });
    const preview = run([WHOLE], { found: [WHOLE], answer: 'repair', repair, preview: true });
    await vi.waitFor(() => expect(repair).toHaveBeenCalledTimes(3));
    gates[CUT](false);
    expect((await first.result).go).toBe(true);
    const cancel = vi.fn().mockResolvedValue(undefined);
    expect(cancelCutOffRepairs(cancel)).toBe(true);
    expect(cancel.mock.calls).toEqual([[CUT2]]);
    gates[CUT2](false);
    expect((await second.result).cancelled).toBe(true);
    expect(cancelCutOffRepairs(cancel)).toBe(false);
    gates[WHOLE](false);
    expect((await preview.result).go).toBe(true);
  });

  it('counts only the copies the queue holds after a cancel', async () => {
    expect(copiesInQueue(new Map([[CUT, { path: 'x' }], [CUT2, null]]))).toBe(1);
    expect(copiesInQueue(undefined)).toBe(0);
    // The footer's line counts the copies in the queue, not every repair.
    expect(cutOffStopLine({ cancelled: true, repaired: new Map([[CUT, null]]) }, false)).toBe('Not started: Repair first was cancelled.');
    expect(cutOffStopLine({ go: false, split: ['a.dem'], repaired: new Map() }, true)).toBe(R.cutOffSplitWhileWaiting(['a.dem'], true));
    expect(cutOffStopLine({ go: true, split: [], repaired: new Map() }, false)).toBe(null);
    expect(R.cutOffRepairsCancelledLog(false, 2, 1, 3, '4 s')).toBe('[repair] before a capture batch: Repair first cancelled after 4 s, 2 of 3 cut-off demos repaired (1 in the queue); not started');
    let release;
    const gate = new Promise((r) => { release = r; });
    const repair = vi.fn().mockResolvedValueOnce(true).mockImplementationOnce(async () => { await gate; return false; });
    const { result, log } = run([CUT, CUT2, WHOLE], { found: [CUT, CUT2, WHOLE], answer: 'repair', repair });
    await vi.waitFor(() => expect(repair).toHaveBeenCalledTimes(2));
    cancelCutOffRepairs(vi.fn().mockResolvedValue(undefined));
    release();
    const out = await result;
    expect(copiesInQueue(out.repaired)).toBe(0);
    expect(log.mock.calls.some(([l]) => l.includes('1 of 3 cut-off demos repaired (0 in the queue)'))).toBe(true);
  });

  it('says it in the same words in every place that names the damage', () => {
    const words = "Damaged demo: cut off at 6:50. It plays up to there. Repair it if it won't open from the game's console.";
    for (const text of [R.cutOffTitle('6:50'), R.detailDamaged('6:50', 'cut_off'), STRINGS.ANALYZER.cutOffDemoNotice('6:50')]) expect(text).toBe(words);
    expect(R.queueButtonTitleCutOff('6:50').startsWith(words)).toBe(true);
    // With the end of the recording missing: more where there is room, short in a hover.
    const full = `${words} The file is missing the end of the recording, so highlights after that may be missing. If you can still copy or download the full demo again, that brings them back. Repair can't.`;
    for (const text of [R.detailDamaged('6:50', 'missing_end'), STRINGS.ANALYZER.cutOffDemoNotice('6:50', true)]) expect(text).toBe(full);
    const short = `${words} The end of the recording is missing: copy or download the demo again if you can.`;
    expect(R.cutOffTitle('6:50', true)).toBe(short);
    expect(R.queueButtonTitleCutOff('6:50', true).startsWith(short)).toBe(true);
  });

  it('does not list a Repair & Split that threw as split: nothing was split', async () => {
    let release;
    const gate = new Promise((r) => { release = r; });
    const rowJob = runRepairJob({ path: CUT }, async () => { await gate; throw new Error('x'); }, null, 'repairSplit');
    rowJob.catch(() => { /* the throw is the point: runRepairJob rejects and the test must not leave it unhandled */ });
    const repair = vi.fn().mockResolvedValue(false);
    const out = await confirmCutOffDemos([CUT], { demos: QUEUE, find: vi.fn().mockResolvedValue(cutOff(CUT)), confirm: vi.fn().mockResolvedValue('repair'), log: vi.fn(), repair, onRepair: () => release() });
    expect(out.split).toEqual([]);
  });

  it('says no Repair first was tried after Start anyway or Cancel', async () => {
    expect((await run([CUT]).result).tried).toBeUndefined();
    expect((await run([CUT], { answer: false }).result).tried).toBeUndefined();
  });

  it('never blocks a launch when the check itself fails, and logs that it did not run', async () => {
    const confirm = vi.fn();
    const log = vi.fn();
    const find = vi.fn().mockRejectedValue(new Error('no backend'));
    expect((await confirmCutOffDemos([CUT], { find, confirm, log })).go).toBe(true);
    expect(confirm).not.toHaveBeenCalled();
    expect(log).toHaveBeenCalledWith(R.cutOffCheckFailedLog('batch', 'no backend'));
    expect(R.cutOffCheckFailedLog('batch', 'no backend')).toContain('for a capture batch');
  });
});

const picks = (path, picked, total = picked) => ({ path, streaks: Array.from({ length: total }, (_, i) => ({ selected: i < picked })) });

describe('picksLostByRepair (#1983)', () => {
  it('finds nothing lost when every picked highlight is in the queue, under its own path or its copy', () => {
    const before = [picks(CUT, 2), picks(WHOLE, 1), picks(CUT2, 0, 3)];
    const copy = picks('C:/demos/cut_match_repaired.dem', 2);
    const after = [copy, picks(WHOLE, 1)];
    expect(picksLostByRepair(before, after, new Map([[CUT, copy]]))).toEqual([]);
  });

  it('names a demo whose repaired copy is not in the queue', () => {
    const before = [picks(CUT, 2), picks(WHOLE, 1)];
    expect(picksLostByRepair(before, [picks(WHOLE, 1)], new Map([[CUT, null]]))).toEqual([{ name: 'cut_match.dem', missing: true, count: 2 }]);
  });

  it('leaves out demos Repair first did not repair: a pick taken off meanwhile is the user\'s', () => {
    expect(picksLostByRepair([picks(WHOLE, 2)], [picks(WHOLE, 1)], new Map())).toEqual([]);
    expect(picksLostByRepair([picks(CUT, 2), picks(WHOLE, 2)], [picks(CUT, 2), picks(WHOLE, 1)], new Map([[CUT, picks(CUT, 2)]]))).toEqual([]);
  });

  it('counts picked highlights whose work did not carry to the copy', () => {
    const copy = picks('C:/demos/cut_match_repaired.dem', 1, 3);
    expect(picksLostByRepair([picks(CUT, 3)], [copy], new Map([[CUT, copy]]))).toEqual([{ name: 'cut_match.dem', missing: false, count: 2 }]);
    expect(STRINGS.REPAIR.cutOffPicksLost([{ name: 'cut_match.dem', missing: false, count: 2 }, { name: 'b.dem', missing: true, count: 1 }]))
      .toBe("Not started: 2 picked highlights of cut_match.dem did not carry to its repaired copy; b.dem's repaired copy is not in the queue. Check the queue and start again.");
  });
});

describe('demoToPreview (#1983)', () => {
  const demo = { path: CUT };
  it('previews the repaired copy, the demo itself when not repaired, and nothing when the copy is not in the queue', () => {
    const copy = { path: 'C:/demos/cut_match_repaired.dem' };
    expect(demoToPreview(demo, { go: true, repaired: new Map([[CUT, copy]]) })).toBe(copy);
    expect(demoToPreview(demo, { go: true, repaired: new Map() })).toBe(demo);
    expect(demoToPreview(demo, { go: true, repaired: new Map([[CUT, null]]) })).toBe(null);
  });
});
