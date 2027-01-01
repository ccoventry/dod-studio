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
    toast: vi.fn(() => ({ isConnected: true })),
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
    await vi.waitFor(() => expect(deps.dismiss).toHaveBeenCalledWith('crash_1.dmp'));
  });

  it('a crash the dialog did not take stays waiting, and says so', async () => {
    const { notice, deps } = setUp({ prompt: 'ask', pending: [CRASH] });
    deps.openReport.mockResolvedValue(false);
    await notice.look({ force: true });
    actionsOf(deps)[0].onClick();
    await vi.waitFor(() => expect(deps.toast).toHaveBeenLastCalledWith(R.CRASH_NOT_TAKEN, 'info', expect.any(Number)));
    expect(deps.dismiss).not.toHaveBeenCalled();
  });

  it('goes on looking after the clock is put back', async () => {
    const { notice, deps, advance } = setUp({ prompt: 'ask', pending: [] });
    await notice.look({ force: true });
    advance(-3 * 60 * 60 * 1000);
    await notice.look();
    expect(deps.look).toHaveBeenCalledTimes(2);
  });

  it('Not now keeps the notice for the next start, not the next look', async () => {
    const { notice, deps, advance } = setUp({ prompt: 'ask', pending: [CRASH] });
    await notice.look({ force: true });
    deps.toast.mock.results[0].value.isConnected = false;
    actionsOf(deps)[1].onClick();
    expect(deps.dismiss).not.toHaveBeenCalled();
    expect(deps.openReport).not.toHaveBeenCalled();
    advance(LOOK_EVERY_MS);
    await notice.look();
    expect(deps.toast).toHaveBeenCalledTimes(1);
  });

  it('a toast closed with its x lets a later crash be asked about', async () => {
    const OTHER = { ...CRASH, id: 'crash_2.dmp', at_unix_secs: CRASH.at_unix_secs + 60 };
    const { notice, deps, advance } = setUp({ prompt: 'ask', pending: [CRASH] });
    await notice.look({ force: true });
    deps.toast.mock.results[0].value.isConnected = false;
    deps.look.mockResolvedValue({ prompt: 'ask', pending: [CRASH, OTHER] });
    advance(LOOK_EVERY_MS);
    await notice.look();
    expect(deps.toast).toHaveBeenCalledTimes(2);
    expect(deps.toast.mock.calls[1][0]).not.toContain(R.crashMore(1));
  });

  it('Not now, or closing the toast, waits for the next start for every crash it asked about', async () => {
    const OLDER = { ...CRASH, id: 'crash_0.dmp', at_unix_secs: CRASH.at_unix_secs - 60 };
    for (const close of ['not now', 'x']) {
      const { notice, deps, advance } = setUp({ prompt: 'ask', pending: [OLDER, CRASH] });
      await notice.look({ force: true });
      if (close === 'not now') actionsOf(deps)[1].onClick();
      deps.toast.mock.results[0].value.isConnected = false;
      advance(LOOK_EVERY_MS);
      await notice.look();
      expect(deps.toast).toHaveBeenCalledTimes(1);
    }
  });

  it('two quick choices are saved one after the other, in order', async () => {
    const { notice, deps } = setUp({ prompt: 'ask', pending: [] });
    let finishFirst;
    const saved = [];
    deps.setPrompt
      .mockImplementationOnce((v) => new Promise((resolve) => { finishFirst = () => { saved.push(v); resolve(); }; }))
      .mockImplementationOnce((v) => { saved.push(v); return Promise.resolve(); });
    const first = notice.choose('off');
    const second = notice.choose('ask');
    await Promise.resolve();
    expect(deps.setPrompt).toHaveBeenCalledTimes(1);
    finishFirst();
    await first;
    await second;
    expect(saved).toEqual(['off', 'ask']);
  });

  it('a look that was running when the user chose is dropped', async () => {
    let finish;
    const { notice, deps, inputs } = setUp(null);
    deps.look.mockReturnValue(new Promise((resolve) => { finish = resolve; }));
    const looking = notice.look({ force: true });
    await notice.choose('off');
    finish({ prompt: 'ask', pending: [CRASH] });
    await looking;
    expect(deps.toast).not.toHaveBeenCalled();
    expect(inputs[1].checked).toBe(true);
  });

  it('a choice that fails to save puts the radio back and says so', async () => {
    const { notice, deps, inputs } = setUp({ prompt: 'ask', pending: [] });
    await notice.look({ force: true });
    deps.setPrompt.mockRejectedValue('disk full');
    await notice.choose('off');
    expect(inputs[0].checked).toBe(true);
    expect(deps.toast).toHaveBeenCalledWith(R.crashPromptFailed('disk full'), 'error', 8000);
  });

  it('Don\'t ask again turns the prompt off and ticks Don\'t ask in the dialog', async () => {
    const { notice, deps, inputs } = setUp({ prompt: 'ask', pending: [CRASH] });
    await notice.look({ force: true });
    actionsOf(deps)[2].onClick();
    await Promise.resolve(); // saves wait their turn behind earlier ones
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

  it('looks again only after a short wait, and shows no second toast while one is up', async () => {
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
    await Promise.resolve();
    expect(deps.setPrompt).toHaveBeenCalledWith('off');
  });
});
