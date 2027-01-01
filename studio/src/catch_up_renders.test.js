import { describe, it, expect, vi, afterEach, beforeEach } from 'vitest';
import { clipsLeftToRender } from './catch_up_renders.js';

const take = (n, extra = {}) => ({ take_folder: `D:/caps/s/b${n}`, captured: true, renderable: true, rendered: false, ...extra });
const finished = (extra = {}) => ({ outcome: 'finished', stream: 'all', may_be_its_render: true, ...extra });
const states = (...renders) => vi.fn(async () => renders.map((list) => ({ exists: true, renders: list })));
const on = () => true;
// The page's own settings are unset: OBS clips are kept as captured.
beforeEach(() => vi.stubGlobal('document', { querySelector: () => null }));
/** The clips counted, for the tests of which are. */
const left = async (batch, io) => (await clipsLeftToRender(batch, io)).clips;

afterEach(() => vi.unstubAllGlobals());

describe('clipsLeftToRender', () => {
  it('counts the captured takes that no finished render has the picture of', async () => {
    const fetchStates = states([], [finished()], [finished({ stream: 'hud:hud' }), { outcome: 'started', stream: 'all' }]);
    expect(await left({ blocks: [take(0), take(1), take(2)] }, { enabled: on, fetchStates })).toBe(2);
    expect(fetchStates).toHaveBeenCalledWith(['D:/caps/s/b0', 'D:/caps/s/b1', 'D:/caps/s/b2']);
  });

  it('counts a take whose folder holds the render of an earlier take', async () => {
    const fetchStates = states([finished({ may_be_its_render: false })]);
    expect(await left({ blocks: [take(0)] }, { enabled: on, fetchStates })).toBe(1);
  });

  it('leaves out a take whose folder is gone since', async () => {
    const fetchStates = async () => [{ exists: false, renders: [] }, { exists: true, renders: [] }];
    expect(await left({ blocks: [take(0), take(1)] }, { enabled: on, fetchStates })).toBe(1);
  });

  it('leaves out clips with nothing to render, without looking at the disk', async () => {
    const fetchStates = states();
    const blocks = [take(0, { renderable: false }), take(1, { captured: false, renderable: false }), take(2, { rendered: true, renderable: false })];
    expect(await left({ blocks }, { enabled: on, fetchStates })).toBe(0);
    expect(fetchStates).not.toHaveBeenCalled();
  });

  it('counts none while Studio leaves the takes to the user, or when their renders cannot be read', async () => {
    const batch = { blocks: [take(0)] };
    expect(await left(batch, { enabled: () => false, fetchStates: states([]) })).toBe(0);
    expect(await left(batch, { enabled: on, fetchStates: async () => null })).toBe(0);
  });

  it('goes by the finish step and Render While Capturing as the page has them', async () => {
    const page = {};
    vi.stubGlobal('document', { querySelector: (selector) => page[selector] ?? null });
    const now = () => left({ blocks: [take(0)] }, { fetchStates: states([]) });
    expect(await now()).toBe(0);
    page['#config-render-while-capturing'] = { checked: true };
    expect(await now()).toBe(1);
    page['#config-render-while-capturing'] = { checked: false };
    page['#config-finish-clips'] = { value: 'finish' };
    expect(await now()).toBe(1);
    page['#config-finish-clips'] = { value: 'off' };
    expect(await now()).toBe(0);
  });
});
