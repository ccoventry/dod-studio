import { describe, it, expect, vi } from 'vitest';
import { freezeLine, startFreezeWarning } from './freeze_warning.js';

describe('the game drew no frame mid-batch (#2388)', () => {
  it('says the game may be frozen, toasting only when it was not shown frozen', () => {
    const line = freezeLine({ frozen: true, seconds: 20.3 }, false);
    expect(line).toEqual({
      text: "The game hasn't drawn a frame for 20 s and may be frozen. The batch is waiting; Cancel Batch ends it.",
      toast: true,
      frozen: true,
      seconds: 20,
    });
    expect(freezeLine({ frozen: true, seconds: 20.3 }, true).toast).toBe(false);
  });

  it('says when it came back, only after a freeze was shown', () => {
    const back = freezeLine({ frozen: false, seconds: 40.6 }, true);
    expect(back.text).toContain('came back after 41 s');
    expect(back.toast).toBe(false);
    expect(back.frozen).toBe(false);
    expect(freezeLine({ frozen: false, seconds: 40 }, false)).toBeNull();
  });

  it('ignores a report it cannot read', () => {
    expect(freezeLine(undefined, false)).toBeNull();
    expect(freezeLine({ frozen: 'yes', seconds: 20 }, false)).toBeNull();
    expect(freezeLine({ frozen: true, seconds: -1 }, false)).toBeNull();
    expect(freezeLine({ frozen: true, seconds: 'soon' }, false)).toBeNull();
  });

  it('shows, toasts once, says when it came back, keeps the line after the batch, clears at the next start', () => {
    const handlers = {};
    const listen = vi.fn((name, fn) => {
      handlers[name] = fn;
      return Promise.resolve(() => {});
    });
    const el = { hidden: true, textContent: '', title: '' };
    const toast = vi.fn();
    startFreezeWarning({ el, listen, toast });
    startFreezeWarning({ el, listen, toast });
    expect(listen).toHaveBeenCalledTimes(2);

    handlers.capture_status({ payload: { running: true } });
    handlers.capture_game_freeze({ payload: { frozen: true, seconds: 20.1 } });
    expect(el.hidden).toBe(false);
    expect(el.textContent).toContain("hasn't drawn a frame for 20 s");
    expect(el.title).not.toBe('');
    expect(toast).toHaveBeenCalledTimes(1);
    // A repeat while still frozen: no second toast.
    handlers.capture_game_freeze({ payload: { frozen: true, seconds: 21 } });
    expect(toast).toHaveBeenCalledTimes(1);

    handlers.capture_game_freeze({ payload: { frozen: false, seconds: 40.2 } });
    expect(el.textContent).toContain('came back after 40 s');
    expect(toast).toHaveBeenCalledTimes(1);

    // Back from an overnight batch: the line is still there.
    handlers.capture_status({ payload: { running: false } });
    expect(el.hidden).toBe(false);

    // The next batch starts clean, and an end with no freeze shown says nothing.
    handlers.capture_status({ payload: { running: true } });
    expect(el.hidden).toBe(true);
    expect(el.textContent).toBe('');
    handlers.capture_game_freeze({ payload: { frozen: false, seconds: 30 } });
    expect(el.hidden).toBe(true);

    // A second freeze is news again.
    handlers.capture_game_freeze({ payload: { frozen: true, seconds: 20 } });
    expect(toast).toHaveBeenCalledTimes(2);
  });

  // A fresh module each time: the listeners are set up once per module.
  async function freshWarning() {
    vi.resetModules();
    const { startFreezeWarning: start } = await import('./freeze_warning.js');
    const handlers = {};
    const listen = (name, fn) => {
      handlers[name] = fn;
      return Promise.resolve(() => {});
    };
    const el = { hidden: true, textContent: '', title: '' };
    start({ el, listen, toast: () => {} });
    return { handlers, el };
  }

  it('says in the past tense that the game was still frozen when the batch ended, for at least the seconds reported', async () => {
    // The hook reports a freeze once, at its threshold, so a batch that ends
    // minutes into a freeze still has only that report's seconds.
    const { handlers, el } = await freshWarning();
    handlers.capture_status({ payload: { running: true } });
    handlers.capture_game_freeze({ payload: { frozen: true, seconds: 20 } });
    handlers.capture_status({ payload: { running: false } });
    expect(el.hidden).toBe(false);
    expect(el.textContent).not.toContain('The batch is waiting');
    expect(el.textContent).toContain('none for at least 20 s');
    expect(el.textContent).toContain("hadn't come back when it ended");
  });

  it('leaves a came-back line as it is when the batch ends', async () => {
    const { handlers, el } = await freshWarning();
    handlers.capture_status({ payload: { running: true } });
    handlers.capture_game_freeze({ payload: { frozen: true, seconds: 20 } });
    handlers.capture_game_freeze({ payload: { frozen: false, seconds: 40.2 } });
    const back = el.textContent;
    handlers.capture_status({ payload: { running: false } });
    expect(el.textContent).toBe(back);
  });
});
