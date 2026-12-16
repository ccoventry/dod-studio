import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ demosWithoutDirectory: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn() }));

const { confirmCutOffDemos } = await import('./cut_off_demos.js');
const { STRINGS } = await import('./strings.js');
const { durationTextMs } = await import('./time_format.js');

const R = STRINGS.REPAIR;
const CUT = 'C:/demos/cut_match.dem';
const CUT2 = 'C:/demos/cut_two.dem';
const WHOLE = 'C:/demos/whole.dem';
const QUEUE = [{ path: CUT }, { path: CUT2 }, { path: WHOLE }];

// The options every call shares: the check finds `found`, the user answers
// `answer`, and the clock moves 1.5 s per read.
function run(paths, { found = [CUT], answer = 'anyway', repair = vi.fn(), preview = false } = {}) {
  const confirm = vi.fn().mockResolvedValue(answer);
  const log = vi.fn();
  const onRepair = vi.fn();
  let t = 0;
  const now = () => (t += 1500);
  const result = confirmCutOffDemos(paths, { preview, demos: QUEUE, find: vi.fn().mockResolvedValue(found), confirm, log, repair, onRepair, now });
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

  it('offers Repair first or Start anyway, saying it plays up to the cut and only playdemo refuses it', async () => {
    const { result, confirm } = run([WHOLE, CUT], { answer: false });
    expect((await result).go).toBe(false);
    const [message, options] = confirm.mock.calls[0];
    expect(message).toBe(R.cutOffBatchMessage(1));
    expect(message).toContain('It plays up to the cut');
    expect(message).toContain('playdemo refuses it until it is repaired');
    expect(options.title).toBe('1 demo was cut off before its end');
    expect(options.choices).toEqual([{ id: 'repair', label: 'Repair first' }, { id: 'anyway', label: 'Start anyway' }]);
    expect(options.details).toEqual([{ primary: 'cut_match.dem', secondary: R.CUT_OFF_DETAIL }]);
  });

  it('never says the game plays none of it or that its clips come out empty', () => {
    for (const text of [R.cutOffBatchMessage(1), R.cutOffBatchMessage(2), R.CUT_OFF_PREVIEW_MESSAGE, R.CUT_OFF_DETAIL, R.CUT_OFF_TITLE, R.queueButtonTitleCutOff('6:50'), R.detailDamaged('6:50', 'cut_off'), STRINGS.ANALYZER.cutOffDemoNotice('6:50')]) {
      expect(text).not.toMatch(/none of it|can't play|no frames|always/);
      expect(text).toMatch(/playdemo/);
    }
  });

  it('Start anyway goes ahead with nothing repaired, and logs the answer', async () => {
    const { result, log, repair } = run([CUT]);
    const out = await result;
    expect(out.go).toBe(true);
    expect(out.repaired.size).toBe(0);
    expect(repair).not.toHaveBeenCalled();
    expect(log).toHaveBeenCalledWith('[repair] before a capture batch: cut_match.dem was cut off before its end (plays up to the cut, playdemo refuses it); went ahead anyway');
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
    expect(log).toHaveBeenCalledWith('[repair] before a capture batch: cut_match.dem, cut_two.dem were cut off before their end (plays up to the cut, playdemo refuses them); repairing first');
    expect(log).toHaveBeenCalledWith('[repair] before a capture batch: not repaired, captured as it is, up to the cut: cut_two.dem');
    expect(log).toHaveBeenCalledWith(R.cutOffRepairsEndedLog(false, 1, 2, durationTextMs(1500)));
    expect(R.cutOffRepairsEndedLog(false, 1, 2, '2 s')).toBe('[repair] before a capture batch: repaired 1 of 2 cut-off demos in 2 s; starting');
  });

  it('a repair that throws, or whose copy the scan did not add, still goes ahead', async () => {
    const repair = vi.fn().mockRejectedValueOnce(new Error('disk')).mockResolvedValueOnce(true);
    const { result } = run([CUT, CUT2], { found: [CUT, CUT2], answer: 'repair', repair });
    const out = await result;
    expect(out.go).toBe(true);
    expect([...out.repaired]).toEqual([[CUT2, null]]);
  });

  it('asks in preview words', async () => {
    const { result, confirm, log } = run([CUT], { preview: true });
    expect((await result).go).toBe(true);
    const [message, options] = confirm.mock.calls[0];
    expect(message).toBe(R.CUT_OFF_PREVIEW_MESSAGE);
    expect(message).toContain('is previewed as it is');
    expect(options.title).toBe(R.CUT_OFF_PREVIEW_TITLE);
    expect(options.choices.map((c) => c.label)).toEqual(['Repair first', 'Launch anyway']);
    expect(log.mock.calls[0][0]).toMatch(/^\[repair\] before a preview: /);
  });

  it('offers only Start anyway when no repair is wired', async () => {
    const confirm = vi.fn().mockResolvedValue('anyway');
    await confirmCutOffDemos([CUT], { find: vi.fn().mockResolvedValue([CUT]), confirm, log: vi.fn(), repair: null });
    expect(confirm.mock.calls[0][1].choices.map((c) => c.id)).toEqual(['anyway']);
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
