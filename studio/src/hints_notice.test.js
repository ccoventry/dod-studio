import { describe, it, expect, vi } from 'vitest';
import { STRINGS } from './strings.js';
import { startHintsNotice, HINTS_NOTICE_TOAST_MS } from './hints_notice.js';

/** A stand-in for the Commands tab button. */
function fakeTab() {
  const tab = new EventTarget();
  return { tab, click: () => tab.dispatchEvent(new Event('click')) };
}

describe('the one-time hints notice (#1819)', () => {
  it('shows at start when due, and the Commands tab does not ask again', async () => {
    const take = vi.fn().mockResolvedValue(true);
    const toast = vi.fn();
    const { tab, click } = fakeTab();
    await startHintsNotice({ take, toast, tab });
    expect(toast).toHaveBeenCalledWith(STRINGS.CAPTURE_CONFIG.HINTS_FOLLOW_AH_NOTICE, 'info', HINTS_NOTICE_TOAST_MS);
    click();
    await Promise.resolve();
    expect(take).toHaveBeenCalledTimes(1);
    expect(toast).toHaveBeenCalledTimes(1);
  });

  it('says nothing at start when not due; the first Commands-tab click asks once more', async () => {
    const take = vi.fn().mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    const toast = vi.fn();
    const { tab, click } = fakeTab();
    await startHintsNotice({ take, toast, tab });
    expect(toast).not.toHaveBeenCalled();
    click();
    await vi.waitFor(() => expect(toast).toHaveBeenCalledTimes(1));
    click();
    await Promise.resolve();
    expect(take).toHaveBeenCalledTimes(2);
  });

  it('a failed start-up ask is retried on the Commands tab', async () => {
    const take = vi.fn().mockRejectedValueOnce(new Error('save failed')).mockResolvedValueOnce(true);
    const toast = vi.fn();
    const { tab, click } = fakeTab();
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    await startHintsNotice({ take, toast, tab });
    expect(toast).not.toHaveBeenCalled();
    click();
    await vi.waitFor(() => expect(toast).toHaveBeenCalledTimes(1));
    err.mockRestore();
  });

  it('the notice says what changed and how to keep demo hints hidden', () => {
    const text = STRINGS.CAPTURE_CONFIG.HINTS_FOLLOW_AH_NOTICE;
    expect(text).toContain('ds_hud_hide_mg_hint');
    expect(text).toContain('ds_hud_hints_follow_ah 1');
    expect(text).toContain('_ah 0');
  });
});
