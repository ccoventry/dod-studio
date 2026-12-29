import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('./ipc_bridge.js', () => ({ matchDemosOf: vi.fn() }));

import { createMatchLine, matchPaths } from './match_line.js';
import { demoOf } from './test_fixtures/recording_copies.js';

const at = (name, ...more) => ({ path: `E:\\${name}.dem`, files: [`E:\\${name}.dem`, ...more] });
const turn = () => new Promise((resolve) => { setTimeout(resolve, 0); });

class FakeNode {
  constructor() { Object.assign(this, { children: [], attributes: {}, hidden: false }); }
  append(...nodes) { this.children.push(...nodes); }
  setAttribute(name, value) { this.attributes[name] = value; }
  addEventListener(_, listener) { this.click = listener; }
}

/** The line for a project of `demos`; `found` is the backend's answer by path. */
function setup(demos, found) {
  const t = { demos, open: [], focused: 0 };
  t.ask = vi.fn(async (path) => found[path] ?? []);
  t.addDemos = vi.fn(() => new Promise((resolve) => { t.end = resolve; }));
  const line = createMatchLine({ getDemos: () => t.demos, addDemos: t.addDemos, ask: t.ask }, {
    onChange: () => { t.has = line.fill(t.open); }, focusAfter: () => { t.focused += 1; },
  });
  const [words, add] = line.node.children;
  t.add = add;
  t.show = (...open) => { t.open = open; t.has = line.fill(open); return turn(); };
  t.says = () => (line.node.hidden ? null : [words.textContent, add.textContent, add.attributes['aria-disabled']]);
  return t;
}

describe('the other demos of a match (#1584)', () => {
  beforeEach(() => vi.stubGlobal('document', { createElement: () => new FakeNode(), activeElement: null }));
  afterEach(() => vi.unstubAllGlobals());

  it('says that the HLTV demo of an open POV demo is on this PC, or the POV ones of an HLTV demo', async () => {
    const [pov, hltv, alone] = [demoOf('pov', [1]), demoOf('hltv', [1], { is_pov: false }), demoOf('alone', [1])];
    const t = setup([pov, hltv, alone], { [pov.path]: [at('proxy')], [hltv.path]: [at('a'), at('b')] });
    await t.show(pov);
    expect(t.says()).toEqual(['The HLTV demo of this match is on this PC too.', 'Add it', 'false']);
    await t.show(hltv);
    expect(t.says()).toEqual(['2 POV demos of this match are on this PC too.', 'Add them', 'false']);
    expect(t.ask.mock.calls).toEqual([[pov.path, false], [hltv.path, true]]);
    await t.show(alone);
    expect([t.has, t.says()]).toEqual([false, null]);
  });

  it('asks each time a demo is opened, and not when it is drawn again', async () => {
    const [a, b] = [demoOf('a', [1]), demoOf('b', [1])];
    const t = setup([a, b], {});
    await t.show(a);
    await t.show(a);
    await t.show(b);
    await t.show(a);
    expect(t.ask).toHaveBeenCalledTimes(3);
  });

  it('adds them once, says that it does, and goes once they are in the project', async () => {
    const pov = demoOf('pov', [1]);
    const t = setup([pov], { [pov.path]: [at('proxy')] });
    await t.show(pov);
    document.activeElement = t.add;
    t.add.click();
    t.add.click();
    expect(t.addDemos.mock.calls).toEqual([[['E:\\proxy.dem']]]);
    // The scan puts it in the project before it ends.
    t.demos = [pov, { ...demoOf('proxy', [1]), path: 'E:\\proxy.dem' }];
    await t.show(pov);
    expect(t.says()).toEqual(['The HLTV demo of this match is on this PC too.', 'Adding…', 'true']);
    t.end();
    await turn();
    expect([t.says(), t.focused]).toEqual([null, 1]);
  });

  it('is there still when adding them came to nothing', async () => {
    const pov = demoOf('pov', [1]);
    const t = setup([pov], { [pov.path]: [at('proxy')] });
    await t.show(pov);
    t.add.click();
    t.end();
    await turn();
    expect(t.says()).toEqual(['The HLTV demo of this match is on this PC too.', 'Add it', 'false']);
  });

  it('names each once for a half in parts, and none when one is in the project by any of its files', () => {
    expect(matchPaths([at('a'), at('b'), at('a')], new Set())).toEqual(['E:\\a.dem', 'E:\\b.dem']);
    expect(matchPaths([at('a'), at('b', 'D:\\cut\\B.dem')], new Set(['d:\\cut\\b.dem']))).toEqual([]);
  });
});
