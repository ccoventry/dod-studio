import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ demosWithoutDirectory: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

const { confirmCutOffDemos, leaveCutOffOutOfReview } = await import('./cut_off_demos.js');
const { STRINGS } = await import('./strings.js');

const R = STRINGS.REPAIR;
const CUT = 'C:/demos/cut_match.dem';
const WHOLE = 'C:/demos/whole.dem';

describe('confirmCutOffDemos', () => {
  it('starts without asking when no demo is cut off, asking the backend once per path', async () => {
    const find = vi.fn().mockResolvedValue([]);
    const confirm = vi.fn();
    expect(await confirmCutOffDemos([WHOLE, WHOLE, null], { find, confirm, log: vi.fn() })).toBe(true);
    expect(find).toHaveBeenCalledWith([WHOLE]);
    expect(confirm).not.toHaveBeenCalled();
  });

  it('asks before a batch with one cut off, naming it, and logs the answer (#1983)', async () => {
    const find = vi.fn().mockResolvedValue([CUT]);
    const confirm = vi.fn().mockResolvedValue(false);
    const log = vi.fn();
    expect(await confirmCutOffDemos([WHOLE, CUT], { find, confirm, log })).toBe(false);
    const [message, options] = confirm.mock.calls[0];
    expect(message).toBe(R.cutOffBatchMessage(1));
    expect(message).toContain("can't play");
    expect(options.title).toBe('1 demo was cut off before its end');
    expect(options.confirmLabel).toBe(R.CUT_OFF_START_ANYWAY);
    expect(options.details).toEqual([{ primary: 'cut_match.dem', secondary: R.CUT_OFF_DETAIL }]);
    expect(log).toHaveBeenCalledWith(R.cutOffAskedLog('a capture batch', ['cut_match.dem'], false));
  });

  it('asks in preview words, and goes ahead when told to', async () => {
    const find = vi.fn().mockResolvedValue([CUT]);
    const confirm = vi.fn().mockResolvedValue(true);
    expect(await confirmCutOffDemos([CUT], { preview: true, find, confirm, log: vi.fn() })).toBe(true);
    const [message, options] = confirm.mock.calls[0];
    expect(message).toBe(R.CUT_OFF_PREVIEW_MESSAGE);
    expect(options.title).toBe(R.CUT_OFF_PREVIEW_TITLE);
    expect(options.confirmLabel).toBe(R.CUT_OFF_PREVIEW_ANYWAY);
  });

  it('never blocks a launch when the check itself fails', async () => {
    const confirm = vi.fn();
    const find = vi.fn().mockRejectedValue(new Error('no backend'));
    expect(await confirmCutOffDemos([CUT], { find, confirm, log: vi.fn() })).toBe(true);
    expect(confirm).not.toHaveBeenCalled();
  });
});

describe('leaveCutOffOutOfReview', () => {
  it('leaves a cut-off demo out, saying which in a toast and the log', async () => {
    const find = vi.fn().mockResolvedValue([CUT]);
    const toast = vi.fn();
    const log = vi.fn();
    const left = await leaveCutOffOutOfReview([WHOLE, CUT], { find, toast, log });
    expect([...left]).toEqual([CUT]);
    const line = R.cutOffReviewLeftOut(['cut_match.dem']);
    expect(line).toContain('cut_match.dem was cut off');
    expect(log).toHaveBeenCalledWith(line);
    expect(toast).toHaveBeenCalledWith(line, 'warning', 12000);
  });

  it('leaves nothing out when none is cut off or the check fails', async () => {
    const toast = vi.fn();
    expect((await leaveCutOffOutOfReview([WHOLE], { find: vi.fn().mockResolvedValue([]), toast, log: vi.fn() })).size).toBe(0);
    expect((await leaveCutOffOutOfReview([WHOLE], { find: vi.fn().mockRejectedValue(new Error('x')), toast, log: vi.fn() })).size).toBe(0);
    expect(toast).not.toHaveBeenCalled();
  });
});
