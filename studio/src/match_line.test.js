import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('./ipc_bridge.js', () => ({ matchDemosOf: vi.fn() }));

import { createMatchLine, matchPaths } from './match_line.js';
import { demoOf } from './test_fixtures/recording_copies.js';

const at = (name, ...more) => ({ path: `E:\\${name}.dem`, files: [`E:\\${name}.dem`, ...more] });
const turn = () => new Promise((resolve) => { setTimeout(resolve, 0); });

class FakeNode {
  constructor() { Object.assign(this, { children: [], attributes: {}, hidden: false }); }
  set textContent(text) { this.text = text; this.writes = (this.writes ?? 0) + (text ? 1 : 0); }
  get textContent() { return this.text ?? ''; }
  append(...nodes) { this.children.push(...nodes); }
  setAttribute(name, value) { this.attributes[name] = value; }
  addEventListener(_, listener) { this.click = listener; }
}

/** The line for a project of `demos`; `found` is the backend's answer by path. */
function setup(demos, found) {
  const t = { demos, open: [], focused: 0, changes: 0 };
  t.ask = vi.fn(async (path) => found[path] ?? []);
  t.addDemos = vi.fn(() => new Promise((resolve) => { t.end = resolve; }));
  const line = createMatchLine({ getDemos: () => t.demos, addDemos: t.addDemos, ask: t.ask }, {
    onChange: () => { t.changes += 1; t.has = line.fill(t.open); }, focusAfter: () => { t.focused += 1; },
  });
  const [words, add] = line.node.children;
  t.add = add;
  t.wrote = () => words.writes;
  t.show = (...open) => { t.open = open; t.has = line.fill(open); return turn(); };
  t.says = () => (line.node.hidden ? null : [words.textContent, add.textContent, add.attributes['aria-disabled']]);
  return t;
}

describe('the other demos of a match (#1584)', () => {
  beforeEach(() => vi.stubGlobal('document', { createElement: () => new FakeNode(), activeElement: null, body: {} }));
  afterEach(() => vi.unstubAllGlobals());

  it('says that the HLTV demo of an open POV demo is on this PC, or the POV ones of an HLTV demo', async () => {
    const [pov, hltv, alone] = [demoOf('pov', [1]), demoOf('hltv', [1], { is_pov: false, signon_maps: ['dod_anzio', 'dod_anzio'] }), demoOf('alone', [1])];
    const t = setup([pov, hltv, alone], { [pov.path]: [at('proxy')], [hltv.path]: [at('a'), at('b')] });
    await t.show(pov);
    expect(t.says()).toEqual(['The HLTV demo of this match is on this PC too.', 'Add it', 'false']);
    await t.show(hltv);
    expect(t.says()).toEqual(['2 POV demos of this match are on this PC too.', 'Add them', 'false']);
    expect(t.ask.mock.calls).toEqual([[pov.path, false, 1], [hltv.path, true, 2]]);
    expect(t.add.title).toBe('E:\\a.dem\nE:\\b.dem');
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
    const other = demoOf('other', [1]);
    const added = { ...demoOf('proxy', [1], { is_pov: false }), path: 'E:\\proxy.dem' };
    const t = setup([pov, other], { [pov.path]: [at('proxy')], [other.path]: [at('next')], 'E:\\proxy.dem': [{ path: pov.path, files: [pov.path] }] });
    await t.show(pov);
    document.activeElement = t.add;
    t.add.click();
    t.add.click();
    expect(t.addDemos.mock.calls).toEqual([[['E:\\proxy.dem']]]);
    // The scan puts it in the project before it ends.
    t.demos = [pov, other, added];
    const adding = ['The HLTV demo of this match is on this PC too.', 'Adding…', 'true'];
    expect(t.says()).toEqual(adding);
    // Another demo's line is its own, and the added one has what it needs.
    await t.show(other);
    expect(t.says()).toEqual([adding[0], 'Add it', 'false']);
    await t.show(added);
    expect(t.says()).toBeNull();
    await t.show(pov);
    expect(t.says()).toEqual(adding);
    t.end();
    await turn();
    expect([t.says(), t.focused]).toEqual([null, 1]);
  });

  it('leaves the focus where the user went while it was adding', async () => {
    const pov = demoOf('pov', [1]);
    const t = setup([pov], { [pov.path]: [at('proxy')] });
    await t.show(pov);
    document.activeElement = t.add;
    t.add.click();
    document.activeElement = { note: true };
    t.demos = [pov, { ...demoOf('proxy', [1]), path: 'E:\\proxy.dem' }];
    t.end();
    await turn();
    expect([t.says(), t.focused]).toEqual([null, 0]);
    // Pressed by a screen reader, say, with the focus nowhere.
    t.demos = [pov];
    await t.show(pov);
    document.activeElement = null;
    t.add.click();
    t.demos = [pov, { ...demoOf('proxy', [1]), path: 'E:\\proxy.dem' }];
    t.end();
    await turn();
    expect([t.says(), t.focused]).toEqual([null, 0]);
  });

  it('goes by the newest answer, and keeps the last one when there is none', async () => {
    const [pov, other] = [demoOf('pov', [1]), demoOf('other', [1])];
    const found = { [pov.path]: [at('proxy')] };
    const t = setup([pov, other], found);
    await t.show(pov);
    await t.show(other);
    t.ask.mockResolvedValueOnce(null);
    await t.show(pov);
    expect(t.says()?.[1]).toBe('Add it');
    await t.show(other);
    found[pov.path] = [];
    await t.show(pov);
    expect([t.has, t.says()]).toEqual([false, null]);
  });

  it('draws nothing for an answer that comes after another demo was opened, nor the same words twice', async () => {
    const [pov, other] = [demoOf('pov', [1]), demoOf('other', [1])];
    const t = setup([pov, other], { [pov.path]: [at('proxy')] });
    let answer;
    t.ask.mockImplementationOnce(() => new Promise((resolve) => { answer = resolve; }));
    await t.show(pov);
    await t.show(other);
    answer([at('proxy')]);
    await turn();
    expect(t.changes).toBe(0);
    await t.show(pov);
    await t.show(pov);
    await t.show(other);
    await t.show(pov);
    expect(t.wrote()).toBe(2);
  });

  it('is there still when adding them came to nothing', async () => {
    const pov = demoOf('pov', [1]);
    const t = setup([pov], { [pov.path]: [at('proxy')] });
    await t.show(pov);
    document.activeElement = t.add;
    t.add.click();
    t.end();
    await turn();
    expect(t.says()).toEqual(['The HLTV demo of this match is on this PC too.', 'Add it', 'false']);
    // Its button is there still, with the focus.
    expect(t.focused).toBe(0);
  });

  it('names each once for a half in parts, and none when one is in the project by any of its files', () => {
    expect(matchPaths([at('a'), at('b'), at('a')], new Set())).toEqual(['E:\\a.dem', 'E:\\b.dem']);
    expect(matchPaths([at('a'), at('b', 'D:\\cut\\B.dem')], new Set(['d:\\cut\\b.dem']))).toEqual([]);
    // One that isn't offered still tells that it is in the project.
    const whole = { path: null, files: ['E:\\whole.dem'] };
    expect(matchPaths([at('piece'), whole], new Set())).toEqual(['E:\\piece.dem']);
    expect(matchPaths([at('piece'), whole], new Set(['e:\\whole.dem']))).toEqual([]);
  });
});
