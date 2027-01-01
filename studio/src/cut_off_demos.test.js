import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ demosWithoutDirectory: vi.fn(), logFrontendEvent: vi.fn(), demoRepairable: vi.fn(), demoSplitStatus: vi.fn(), cancelDemoRepair: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn() }));

const { confirmCutOffDemos, setCutOffRepair, picksLostByRepair, demoToPreview, cancelCutOffRepairs, copiesInQueue, cutOffStopLine, stalledAmong } = await import('./cut_off_demos.js');
const { runRepairJob } = await import('./queue_repair_hint.js');
const { ALREADY_REPAIRING } = await import('./repair_error.js');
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
    const details = [R.cutOffTitle('6:50'), R.queueButtonTitleCutOff('6:50'), R.detailDamaged('6:50', 'cut_off'), R.MISSING_END, R.cutOffTitle('6:50', true), STRINGS.ANALYZER.cutOffDemoNotice('6:50')];
    for (const text of [...offers, ...details]) {
      expect(text).not.toMatch(/none of it|can't play|no frames|always/);
      // Words for someone who doesn't know the file format or the console.
      expect(text).not.toMatch(/directory|viewdemo|playdemo/);
    }
  });

  it('says a full copy can bring back the end a finished recording lost, and Repair cannot', async () => {
    const ask = async (found, options) => {
      const { result, confirm } = run(found, { found, answer: false, ...options });
      await result;
      return [confirm.mock.calls[0][0], confirm.mock.calls[0][1].details.map((d) => d.secondary)];
    };
    const one = " The file is missing the end of the recording, so its last highlights may be missing. If you can still copy or download the full demo, add it to the queue again to bring them back. Repair can't bring back a missing end.";
    expect(R.MISSING_END).toBe(one);
    expect(await ask([CUT], { missing: [CUT] })).toEqual([R.cutOffBatchMessage(1) + one, ['Plays up to the cut']]);
    expect(await ask([CUT, CUT2], { missing: [CUT2] })).toEqual([
      R.cutOffBatchMessage(2) + one.replace('The file is', '1 of these files is'),
      ['Plays up to the cut', 'Plays up to the cut, the rest is missing'],
    ]);
    const [both] = await ask([CUT, CUT2], { missing: [CUT, CUT2] });
    expect(both).toBe(`${R.cutOffBatchMessage(2)} These files are missing the end of the recording, so their last highlights may be missing. If you can still copy or download the full demos, add them to the queue again to bring them back. Repair can't bring back a missing end.`);
    expect(await ask([CUT], { missing: [CUT], preview: true })).toEqual([R.cutOffPreviewMessage() + one, ['Plays up to the cut']]);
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

  it('a demo being repaired elsewhere stops it, saying so, and is not played unrepaired (#2618)', async () => {
    const copy = { path: 'C:/demos/cut_two_repaired.dem' };
    const repair = vi.fn(async (demo) => (demo.path === CUT ? ALREADY_REPAIRING : copy));
    const { result, log } = run([CUT, CUT2], { found: [CUT, CUT2], answer: 'repair', repair });
    const out = await result;
    expect(out).toMatchObject({ go: false, tried: true, cancelled: false, split: [], elsewhere: ['cut_match.dem'] });
    expect([...out.repaired]).toEqual([[CUT2, copy]]);
    const line = 'Not started: cut_match.dem is already being repaired. Once that repair ends, press Add its repair or Add its maps if its row offers one. Check the queue and start again.';
    expect(cutOffStopLine(out, false)).toBe(line);
    expect(log).toHaveBeenCalledWith(`[repair] before a capture batch: ${line}`);
    expect(log.mock.calls.some(([l]) => /not repaired|going on with the checks/.test(l))).toBe(false);
    expect(R.cutOffRepairedElsewhere(['a.dem', 'b.dem'], true)).toBe('Not launched: a.dem, b.dem are already being repaired. Once that repair ends, press Add its repair or Add its maps if their rows offer one. Check the queue and launch again.');
  });

  it('the stop line names a demo split meanwhile and one repaired elsewhere (#2618)', () => {
    expect(cutOffStopLine({ split: ['a.dem'], elsewhere: ['b.dem'] }, false))
      .toBe(`${R.cutOffSplitWhileWaiting(['a.dem'], false)} ${R.cutOffRepairedElsewhere(['b.dem'], false)}`);
    expect(cutOffStopLine({ split: [], elsewhere: [] }, false)).toBe(null);
  });

  it('a row repair it waited on that was turned away for one elsewhere stops it too (#2618)', async () => {
    let release;
    const gate = new Promise((r) => { release = r; });
    const rowJob = runRepairJob({ path: CUT }, async () => { await gate; return ALREADY_REPAIRING; }, null, 'repairSplit');
    const repair = vi.fn();
    const confirm = vi.fn().mockResolvedValue('repair');
    const out = await confirmCutOffDemos([CUT], { demos: QUEUE, find: vi.fn().mockResolvedValue(cutOff(CUT)), confirm, log: vi.fn(), repair, onRepair: () => release() });
    await rowJob;
    expect(repair).not.toHaveBeenCalled();
    expect(out).toMatchObject({ go: false, split: [], elsewhere: ['cut_match.dem'] });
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

  it('a row repair turned away while the ask was open is tried again: the one elsewhere can be over (#2618)', async () => {
    const copy = { path: 'C:/demos/cut_match_repaired.dem' };
    const confirm = vi.fn(async () => { await runRepairJob({ path: CUT }, async () => ALREADY_REPAIRING); return 'repair'; });
    const repair = vi.fn().mockResolvedValue(copy);
    const out = await confirmCutOffDemos([CUT], { demos: QUEUE, find: vi.fn().mockResolvedValue(cutOff(CUT)), confirm, log: vi.fn(), repair });
    expect(repair).toHaveBeenCalledTimes(1);
    expect(out).toMatchObject({ go: true, elsewhere: [] });
    expect([...out.repaired]).toEqual([[CUT, copy]]);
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
    // With the end of the recording missing, a hover says it in one line, last.
    const short = " The end of the recording is missing: Repair can't bring it back, but a full copy of the demo can.";
    expect(R.cutOffTitle('6:50', true)).toBe(words + short);
    for (const title of [R.queueButtonTitleCutOff, R.queueButtonTitle]) expect(title('6:50', true)).toBe(title('6:50') + short);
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

  it('names a demo whose copy is not in the queue though its cut-off original still is (its scan was cancelled, #1735)', () => {
    const before = [picks(CUT, 2), picks(WHOLE, 1)];
    const after = [picks(CUT, 2), picks(WHOLE, 1)];
    expect(picksLostByRepair(before, after, new Map([[CUT, null]]))).toEqual([{ name: 'cut_match.dem', missing: true, count: 2 }]);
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

describe('a connection stall that stops a demo outside DoD Studio (#2297)', () => {
  const STALL = { path: 'C:/demos/stalled.dem', stall_stop_secs: 335.53, damage: null };
  const demos = [...QUEUE, STALL];
  const ask = async (paths, { found = [], answer = 'anyway', repair = vi.fn(), preview = false } = {}) => {
    const confirm = vi.fn().mockResolvedValue(answer);
    const log = vi.fn();
    const out = await confirmCutOffDemos(paths, { preview, demos, find: vi.fn().mockResolvedValue(found), confirm, log, repair });
    return { out, confirm, lines: log.mock.calls.map(([line]) => line) };
  };

  it('gets the same offer as a cut-off demo, saying where it stops and that Studio plays through it', async () => {
    const { out, confirm, lines } = await ask([WHOLE, STALL.path]);
    expect(out.go).toBe(true);
    const [message, options] = confirm.mock.calls[0];
    expect(options.title).toBe('1 demo stops partway outside DoD Studio');
    expect(message).toBe("The connection stalled during the recording, and the game by itself stops there. DoD Studio plays through it, so its highlights capture as usual. Repairing is optional, and makes the demo playable outside DoD Studio too.");
    expect(options.choices).toEqual([{ id: 'repair', label: 'Repair first' }, { id: 'anyway', label: 'Start anyway' }]);
    expect(options.details).toEqual([{ primary: 'stalled.dem', secondary: 'Outside DoD Studio, it stops at 5:35' }]);
    expect(lines).toEqual(['[repair] before a capture batch: outside DoD Studio, a connection stall stops stalled.dem at 5:35 (plays through it here); went ahead anyway']);
  });

  it('is repaired by Repair first, and one that is not says so without a cut', async () => {
    const copy = { path: 'C:/demos/stalled_repaired.dem' };
    const repaired = await ask([STALL.path], { answer: 'repair', repair: vi.fn().mockResolvedValue(copy) });
    expect([...repaired.out.repaired]).toEqual([[STALL.path, copy]]);
    expect(repaired.lines.at(-1)).toMatch(/repaired 1 of 1 demo in /);
    const not = await ask([STALL.path], { answer: 'repair', repair: vi.fn().mockResolvedValue(false) });
    expect(not.out.go).toBe(true);
    expect(not.lines).toContain('[repair] before a capture batch: not repaired, captured as it is: stalled.dem');
  });

  it('shares one question with a cut-off demo', async () => {
    const { confirm, lines } = await ask([CUT, STALL.path], { found: cutOff(CUT) });
    expect(confirm).toHaveBeenCalledTimes(1);
    const [message, options] = confirm.mock.calls[0];
    expect(options.title).toBe('2 demos can be repaired first');
    expect(message).toMatch(/as usual \(a cut-off demo's up to the cut\)/);
    expect(message.includes('missing the end')).toBe(false);
    expect(options.details.map((d) => d.primary)).toEqual(['cut_match.dem', 'stalled.dem']);
    expect(lines).toHaveLength(2);
  });

  it('still says which demo lacks its end when it shares the question', async () => {
    const { confirm } = await ask([CUT, STALL.path], { found: [{ path: CUT, missing_end: true }] });
    const [message, options] = confirm.mock.calls[0];
    expect(message).toMatch(/1 of these files is missing the end of the recording/);
    expect(options.details[0].secondary).toBe('Plays up to the cut, the rest is missing');
    expect(options.details[1].secondary).toMatch(/^Outside DoD Studio, it stops at /);
  });

  it('asks in preview words before a preview', async () => {
    const { confirm } = await ask([STALL.path], { preview: true });
    const [message, options] = confirm.mock.calls[0];
    expect(options.title).toBe('This demo stops partway outside DoD Studio');
    expect(message).toMatch(/highlights preview as usual/);
    expect(options.choices[1]).toEqual({ id: 'anyway', label: 'Launch anyway' });
  });

  it('lists only stalled demos that play now and are not damaged or cut off', () => {
    const at = (path, more) => ({ path, stall_stop_secs: 10, ...more });
    const all = [at('a.dem'), at('b.dem', { damage: { read_up_to_secs: 5 } }), at('c.dem'), at('d.dem', { stall_stop_secs: null }), at('e.dem')];
    expect(stalledAmong(['a.dem', 'b.dem', 'c.dem', 'd.dem', null], all, ['c.dem'])).toEqual([{ path: 'a.dem', clock: '0:10' }]);
    expect(stalledAmong(['a.dem'], undefined)).toEqual([]);
  });
});
