import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({
  crashNotices: vi.fn(), dismissCrashNotice: vi.fn(), setCrashPrompt: vi.fn(), logFrontendEvent: vi.fn(),
}));

const { STRINGS } = await import('./strings.js');
const { createCrashNotice, LOOK_EVERY_MS } = await import('./crash_notice.js');

const R = STRINGS.REPORT;
const CRASH = { id: 'crash_1.dmp', source: 'game', at_unix_secs: 1766292120, detail: null, dump: 'D/crash_1.dmp' };

/** A radio stand-in for the dialog's "After a crash" choice. */
function radio(value) {
  const input = new EventTarget();
  input.value = value;
  input.checked = false;
  return input;
}

function setUp(found, nowMs = 1766292600000) {
  const inputs = [radio('ask'), radio('off')];
  let clock = nowMs;
  const deps = {
    look: vi.fn().mockResolvedValue(found),
    dismiss: vi.fn().mockResolvedValue(undefined),
    setPrompt: vi.fn().mockResolvedValue(undefined),
    openReport: vi.fn(),
    toast: vi.fn(),
    log: vi.fn(),
    now: () => new Date(clock),
    promptInputs: () => inputs,
  };
  const notice = createCrashNotice(deps);
  return { notice, deps, inputs, advance: (ms) => { clock += ms; } };
}

const actionsOf = (deps) => deps.toast.mock.calls[0][3].actions;

describe('the crash prompt', () => {
  it('asks about a waiting crash with Review, Not now and Don\'t ask again', async () => {
    const { notice, deps, inputs } = setUp({ prompt: 'ask', pending: [CRASH] });
    await notice.look({ force: true });
    expect(deps.toast).toHaveBeenCalledTimes(1);
    expect(actionsOf(deps).map((a) => a.label)).toEqual([R.CRASH_REVIEW, R.CRASH_NOT_NOW, R.CRASH_NEVER]);
    expect(inputs[0].checked).toBe(true);
  });

  it('Review opens the report filled in and answers the notice; nothing is sent', async () => {
    const { notice, deps } = setUp({ prompt: 'ask', pending: [CRASH] });
    await notice.look({ force: true });
    actionsOf(deps)[0].onClick();
    expect(deps.openReport).toHaveBeenCalledWith(expect.objectContaining({ where: 'game' }));
    expect(deps.dismiss).toHaveBeenCalledWith('crash_1.dmp');
  });

  it('Not now leaves the notice for the next look', async () => {
    const { notice, deps } = setUp({ prompt: 'ask', pending: [CRASH] });
    await notice.look({ force: true });
    actionsOf(deps)[1].onClick();
    expect(deps.dismiss).not.toHaveBeenCalled();
    expect(deps.openReport).not.toHaveBeenCalled();
  });

  it('Don\'t ask again turns the prompt off and ticks Don\'t ask in the dialog', async () => {
    const { notice, deps, inputs } = setUp({ prompt: 'ask', pending: [CRASH] });
    await notice.look({ force: true });
    actionsOf(deps)[2].onClick();
    expect(deps.setPrompt).toHaveBeenCalledWith('off');
    expect(inputs[1].checked).toBe(true);
  });

  it('asks nothing with the prompt off, or with nothing waiting', async () => {
    for (const found of [{ prompt: 'off', pending: [CRASH] }, { prompt: 'ask', pending: [] }, null]) {
      const { notice, deps } = setUp(found);
      await notice.look({ force: true });
      expect(deps.toast).not.toHaveBeenCalled();
    }
  });

  it('looks again only after a minute, and shows no second toast while one is up', async () => {
    const { notice, deps, advance } = setUp({ prompt: 'ask', pending: [CRASH] });
    await notice.look({ force: true });
    await notice.look();
    expect(deps.look).toHaveBeenCalledTimes(1);
    advance(LOOK_EVERY_MS);
    await notice.look();
    expect(deps.look).toHaveBeenCalledTimes(2);
    expect(deps.toast).toHaveBeenCalledTimes(1);
  });

  it('the dialog\'s choice saves the prompt', async () => {
    const { deps, inputs } = setUp({ prompt: 'ask', pending: [] });
    inputs[1].checked = true;
    inputs[1].dispatchEvent(new Event('change'));
    expect(deps.setPrompt).toHaveBeenCalledWith('off');
  });
});
