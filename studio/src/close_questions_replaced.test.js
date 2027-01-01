// The window's X while an update asks one of closing's questions: the close
// asks it too, in the same box, and the update must hear that its own was not
// answered (#2206). Left waiting, its button stays greyed out until Studio
// restarts. The real themed_confirm.js, whose box the two share.
import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ getRenderJobs: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./p47_convert_pane.js', () => ({ p47RunKind: () => null, stopP47Run: vi.fn() }));

const { confirmCloseDuringRenders } = await import('./render_close_prompt.js');
const { confirmCloseDuringP47 } = await import('./p47_close_prompt.js');
const { dismissThemedConfirm, isThemedConfirmOpen } = await import('./themed_confirm.js');

const stop = vi.fn(async () => {});
const QUESTIONS = {
  'the running renders': () => confirmCloseDuringRenders({ fetchJobs: async () => [{ status: 'Rendering' }] }),
  'the protocol-47 convert': () => confirmCloseDuringP47({ runKind: () => 'convert', stop }),
};

describe('a close question another close takes the place of', () => {
  it.each(Object.entries(QUESTIONS))('is answered no, about %s', async (_, ask) => {
    const answers = [];
    const update = ask().then((yes) => answers.push(['update', yes]));
    await vi.waitFor(() => expect(isThemedConfirmOpen()).toBe(true));
    const close = ask().then((yes) => answers.push(['close', yes]));
    await vi.waitFor(() => expect(answers).toEqual([['update', false]]));
    dismissThemedConfirm(false);
    await Promise.all([update, close]);
    expect(answers).toEqual([['update', false], ['close', false]]);
    expect(stop).not.toHaveBeenCalled();
  });
});
