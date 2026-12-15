import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ demosWithoutDirectory: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { confirmCutOffDemos, leaveCutOffOutOfReview } = await import('./cut_off_demos.js');
const { STRINGS } = await import('./strings.js');

const R = STRINGS.REPAIR;
const CUT = 'C:/demos/cut_match.dem';
const WHOLE = 'C:/demos/whole.dem';
// The queue's entries: the cut-off one noted as damaged, as a scan on this
// build notes it, so its row has Damaged · Repair.
const QUEUE = [{ path: CUT, damage: { read_up_to_secs: 410 } }, { path: WHOLE, damage: null }];

describe('confirmCutOffDemos', () => {
  it('starts without asking when no demo is cut off, asking the backend once per path', async () => {
    const find = vi.fn().mockResolvedValue([]);
    const confirm = vi.fn();
    expect(await confirmCutOffDemos([WHOLE, WHOLE, null], { find, confirm, log: vi.fn() })).toBe(true);
    expect(find).toHaveBeenCalledWith([WHOLE]);
    expect(confirm).not.toHaveBeenCalled();
  });

  it('asks before a batch with one cut off, naming it and its row\'s Repair (#1983)', async () => {
    const find = vi.fn().mockResolvedValue([CUT]);
    const confirm = vi.fn().mockResolvedValue(false);
    expect(await confirmCutOffDemos([WHOLE, CUT], { demos: QUEUE, find, confirm, log: vi.fn() })).toBe(false);
    const [message, options] = confirm.mock.calls[0];
    expect(message).toBe(R.cutOffBatchMessage(1, true));
    expect(message).toContain("can't play");
    expect(message).toContain("the row's Damaged · Repair");
    expect(options.title).toBe('1 demo was cut off before its end');
    expect(options.confirmLabel).toBe(R.CUT_OFF_START_ANYWAY);
    expect(options.details).toEqual([{ primary: 'cut_match.dem', secondary: R.CUT_OFF_DETAIL }]);
  });

  it('never promises Repair works, and says what is left when it can\'t', () => {
    for (const text of [R.cutOffBatchMessage(2, true), R.cutOffPreviewMessage(false), R.CUT_OFF_TITLE, R.queueButtonTitleCutOff('6:50'), R.detailDamaged('6:50', 'cut_off')]) {
      expect(text).not.toMatch(/always|until it is repaired/);
      expect(text).toContain('only a whole copy of the demo will play');
    }
  });

  it('logs which demo was cut off and the answer, in the singular for one', async () => {
    const log = vi.fn();
    await confirmCutOffDemos([CUT], { find: vi.fn().mockResolvedValue([CUT]), confirm: vi.fn().mockResolvedValue(false), log });
    expect(log).toHaveBeenCalledWith("[repair] before a capture batch: cut_match.dem was cut off before its end, so the game can't play it; not started");
    expect(R.cutOffAskedLog(true, ['a.dem', 'b.dem'], true)).toBe("[repair] before a preview: a.dem, b.dem were cut off before their end, so the game can't play them; went ahead anyway");
  });

  it('names only Damaged Demos for a demo whose queue row has no Repair (scanned before #1983)', async () => {
    const find = vi.fn().mockResolvedValue([CUT]);
    const confirm = vi.fn().mockResolvedValue(false);
    const stale = [{ path: CUT, damage: null }];
    await confirmCutOffDemos([CUT], { demos: stale, find, confirm, log: vi.fn() });
    const [message, options] = confirm.mock.calls[0];
    expect(message).toBe(R.cutOffBatchMessage(1, false));
    expect(message).not.toContain('Damaged · Repair');
    expect(message).toContain('Damaged Demos in the Demo Auditor');
    expect(options.details[0].secondary).toBe(R.CUT_OFF_DETAIL_NO_ROW);
  });

  it('asks in preview words, and goes ahead when told to', async () => {
    const find = vi.fn().mockResolvedValue([CUT]);
    const confirm = vi.fn().mockResolvedValue(true);
    expect(await confirmCutOffDemos([CUT], { preview: true, demos: QUEUE, find, confirm, log: vi.fn() })).toBe(true);
    const [message, options] = confirm.mock.calls[0];
    expect(message).toBe(R.cutOffPreviewMessage(true));
    expect(options.title).toBe(R.CUT_OFF_PREVIEW_TITLE);
    expect(options.confirmLabel).toBe(R.CUT_OFF_PREVIEW_ANYWAY);
  });

  it('never blocks a launch when the check itself fails, and logs that it did not run', async () => {
    const confirm = vi.fn();
    const log = vi.fn();
    const find = vi.fn().mockRejectedValue(new Error('no backend'));
    expect(await confirmCutOffDemos([CUT], { find, confirm, log })).toBe(true);
    expect(confirm).not.toHaveBeenCalled();
    expect(log).toHaveBeenCalledWith(R.cutOffCheckFailedLog('batch', 'no backend'));
    expect(R.cutOffCheckFailedLog('batch', 'no backend')).toContain('for a capture batch');
  });
});

describe('leaveCutOffOutOfReview', () => {
  it('leaves a cut-off demo out, saying which in a toast and the log', async () => {
    const find = vi.fn().mockResolvedValue([CUT]);
    const toast = vi.fn();
    const log = vi.fn();
    const left = await leaveCutOffOutOfReview([WHOLE, CUT], { demos: QUEUE, find, toast, log });
    expect([...left]).toEqual([CUT]);
    const line = R.cutOffReviewLeftOut(['cut_match.dem'], true);
    expect(line).toContain('cut_match.dem was cut off');
    expect(log).toHaveBeenCalledWith(line);
    expect(toast).toHaveBeenCalledWith(line, 'warning', 12000);
  });

  it('names only Damaged Demos when the row has no Repair', async () => {
    const toast = vi.fn();
    await leaveCutOffOutOfReview([CUT], { demos: [{ path: CUT, damage: null }], find: vi.fn().mockResolvedValue([CUT]), toast, log: vi.fn() });
    expect(toast.mock.calls[0][0]).toBe(R.cutOffReviewLeftOut(['cut_match.dem'], false));
    expect(toast.mock.calls[0][0]).not.toContain('Damaged · Repair');
  });

  it('leaves nothing out when none is cut off or the check fails, logging the failure', async () => {
    const toast = vi.fn();
    const log = vi.fn();
    expect((await leaveCutOffOutOfReview([WHOLE], { find: vi.fn().mockResolvedValue([]), toast, log })).size).toBe(0);
    expect(log).not.toHaveBeenCalled();
    expect((await leaveCutOffOutOfReview([WHOLE], { find: vi.fn().mockRejectedValue(new Error('x')), toast, log })).size).toBe(0);
    expect(toast).not.toHaveBeenCalled();
    expect(log).toHaveBeenCalledWith(R.cutOffCheckFailedLog('review', 'x'));
  });
});
