import { describe, it, expect, vi } from 'vitest';
vi.mock('./ipc_bridge.js', () => ({ otherDemoCopies: vi.fn() }));

vi.mock('./outside_copy.js', async (original) => {
  const real = await original();
  return { ...real, betterOutside: vi.fn(real.betterOutside) };
});

import { betterOutside } from './outside_copy.js';
import { createOutsideCopies } from './outside_copies.js';
import { demoOf } from './test_fixtures/recording_copies.js';

const short = (name, extra = {}) => demoOf(name, [1], { file_key: '200-a', tickrate: 100, playback_frames: 100_000, ...extra });
const longer = (name, extra = {}) => ({ path: `E:\\${name}.dem`, size: 300, lengthSecs: 2000, maps: ['dod_anzio'], scan: null, driveGone: false, ...extra });
const turn = () => new Promise((resolve) => { setTimeout(resolve, 0); });

/** `known`: the backend's copies by the path asked about. */
function setup(demos, known) {
  const t = { demos, known, changes: 0, target: new EventTarget() };
  t.ask = vi.fn(async (asked) => (t.known ? asked.map(({ path }) => t.known[path] ?? []) : null));
  t.copies = createOutsideCopies({ getDemos: () => t.demos, ask: t.ask, target: t.target });
  t.stop = t.copies.onChange(() => { t.changes += 1; });
  t.names = () => t.demos.map((d) => t.copies.betterOf(d)?.better.path ?? null);
  t.askedOf = () => t.ask.mock.calls.map(([asked, readStarts]) => [asked.map((a) => a.path), readStarts]);
  return t;
}

describe('asking which copies are on this PC (#1584)', () => {
  it('asks once for a whole list, reading no file for it, and says when there is one', async () => {
    const [a, b] = [short('a'), short('b')];
    const t = setup([a, b], { [a.path]: [longer('whole')] });
    expect(t.names()).toEqual([null, null]);
    expect(t.names()).toEqual([null, null]);
    await turn();
    expect(t.askedOf()).toEqual([[[a.path, b.path], false]]);
    expect(t.names()).toEqual(['E:\\whole.dem', null]);
    expect(t.changes).toBe(1);
    await turn();
    expect(t.ask).toHaveBeenCalledTimes(1);
  });

  it('tells the backend what this version scanned, and no more of an older scan than its file', async () => {
    const now = short('now', { damage: { read_up_to_secs: 5, bytes_unread: 500 }, stall_stop_secs: 3 });
    const old = short('old', { highlights_version: 1 });
    const t = setup([now, old], {});
    t.names();
    await turn();
    expect(t.ask.mock.calls[0][0]).toEqual([
      { path: now.path, fileKey: '200-a', modifiedUnixSecs: 1700000000, scan: { lengthSecs: 1000, maps: ['dod_anzio'], damaged: true, noCameraData: false, stalls: true, isHltv: false } },
      { path: old.path, fileKey: '200-a', modifiedUnixSecs: 1700000000 },
    ]);
  });

  it('asks again each time a demo is opened, reading its start, but not at each mark', async () => {
    const [a, b] = [short('a'), short('b')];
    const t = setup([a, b], {});
    t.copies.opened([a]);
    t.copies.opened([a]);
    await turn();
    t.known = { [a.path]: [longer('whole')] };
    t.copies.opened([b]);
    t.copies.opened([a]);
    await turn();
    expect(t.askedOf()).toEqual([[[a.path], true], [[b.path], true], [[a.path], true]]);
    expect(t.names()).toEqual(['E:\\whole.dem', null]);
    // A half's parts are open together.
    t.copies.opened([a, b]);
    t.copies.opened([a, b]);
    t.copies.opened([]);
    expect(t.ask).toHaveBeenCalledTimes(4);
  });

  it('asks again on focus only for a copy whose drive was gone', async () => {
    const [a, b] = [short('a'), short('b')];
    const t = setup([a, b], { [a.path]: [longer('whole', { driveGone: true })], [b.path]: [longer('there')] });
    t.names();
    await turn();
    t.known = { [a.path]: [longer('whole')] };
    t.target.dispatchEvent(new Event('focus'));
    await turn();
    expect(t.askedOf().at(-1)).toEqual([[a.path], false]);
    expect(t.copies.betterOf(a).better.driveGone).toBe(false);
    expect(t.changes).toBe(2);
    t.target.dispatchEvent(new Event('focus'));
    expect(t.ask).toHaveBeenCalledTimes(2);
  });

  it('asks about a drive that is back as for an open demo, once the demo was opened', async () => {
    const [a, b] = [short('a'), short('b')];
    const gone = [longer('whole', { driveGone: true })];
    const t = setup([a, b], { [a.path]: gone, [b.path]: gone });
    t.names();
    t.copies.opened([a]);
    await turn();
    t.target.dispatchEvent(new Event('focus'));
    await turn();
    expect(t.askedOf().slice(-2)).toEqual([[[a.path], true], [[b.path], false]]);
  });

  it('keeps an open demo\'s answer when the one for the list comes after it', async () => {
    const a = short('a');
    const t = setup([a], {});
    let answerList;
    t.ask.mockImplementation((_, opened) => (opened ? Promise.resolve([[longer('whole')]]) : new Promise((resolve) => { answerList = resolve; })));
    t.names();
    await turn();
    t.copies.opened([a]);
    await turn();
    expect(t.names()).toEqual(['E:\\whole.dem']);
    answerList([[]]);
    await turn();
    expect(t.names()).toEqual(['E:\\whole.dem']);
  });

  it('uses the answer for the list until the open demo\'s comes, and asks no more meanwhile', async () => {
    const a = short('a');
    const t = setup([a], {});
    let answerOpen;
    t.ask.mockImplementation((_, opened) => (opened ? new Promise((resolve) => { answerOpen = resolve; }) : Promise.resolve([[longer('whole')]])));
    t.copies.opened([a]);
    t.names();
    await turn();
    t.names();
    await turn();
    answerOpen([[longer('best')]]);
    await turn();
    expect(t.names()).toEqual(['E:\\best.dem']);
    expect(t.ask).toHaveBeenCalledTimes(1);

    // The list was asked first.
    const b = short('b');
    t.demos = [b];
    t.names();
    t.copies.opened([b]);
    await turn();
    expect(t.names()).toEqual(['E:\\whole.dem']);
    t.names();
    await turn();
    expect(t.ask).toHaveBeenCalledTimes(3);
    answerOpen([[longer('best')]]);
    await turn();
    expect(t.names()).toEqual(['E:\\best.dem']);
  });

  it('keeps the answer for the list when the open demo\'s question fails, whichever comes first', async () => {
    for (const listFirst of [true, false]) {
      const a = short('a');
      const t = setup([a], {});
      t.ask.mockImplementation(async (_, opened) => {
        if (opened !== listFirst) await turn();
        return opened ? null : [[longer('whole')]];
      });
      t.names();
      t.copies.opened([a]);
      await new Promise((resolve) => { setTimeout(resolve, 20); });
      expect(t.names()).toEqual(['E:\\whole.dem']);
    }
  });

  it('asks nothing again on focus while it is still asking, or with nobody listening', async () => {
    const a = short('a');
    const t = setup([a], { [a.path]: [longer('whole', { driveGone: true })] });
    t.names();
    await turn();
    const focus = () => t.target.dispatchEvent(new Event('focus'));
    focus();
    focus();
    await turn();
    expect(t.ask).toHaveBeenCalledTimes(2);
    t.stop();
    focus();
    expect(t.ask).toHaveBeenCalledTimes(2);
  });

  it('works out each answer once for all the draws of a list, until the project changes', async () => {
    const [a, b] = [short('a'), short('b')];
    const t = setup([a, b], { [a.path]: [longer('whole')], [b.path]: [longer('whole')] });
    t.names();
    await turn();
    betterOutside.mockClear();
    for (let draw = 0; draw < 3; draw++) {
      t.names();
      await null;
    }
    expect(betterOutside.mock.calls.length).toBeLessThanOrEqual(2);
    t.demos = [a, { ...short('whole'), path: 'E:\\whole.dem' }];
    expect(t.names()[0]).toBeNull();
    t.demos = [a];
    expect(t.names()).toEqual(['E:\\whole.dem']);
    a.missing = true;
    await null;
    expect(t.names()).toEqual([null]);
  });

  it('says no more of a copy that turned out no better, for that demo', async () => {
    const [a, b] = [short('a'), short('b')];
    const all = [longer('whole'), longer('next', { lengthSecs: 1500 })];
    const t = setup([a, b], { [a.path]: all, [b.path]: all });
    t.names();
    await turn();
    t.copies.refuse(a, 'e:/Whole.dem');
    expect(t.names()).toEqual(['E:\\next.dem', 'E:\\whole.dem']);
    t.copies.refuse(a, 'E:\\next.dem');
    expect(t.names()).toEqual([null, 'E:\\whole.dem']);
  });

  it('says nothing when the backend cannot answer, or once nobody listens', async () => {
    const a = short('a');
    const t = setup([a], null);
    t.names();
    await turn();
    expect(t.names()).toEqual([null]);
    expect(t.changes).toBe(0);
    t.known = { [a.path]: [longer('whole')] };
    t.stop();
    t.copies.opened([a]);
    await turn();
    expect(t.names()).toEqual(['E:\\whole.dem']);
    expect(t.changes).toBe(0);
  });
});
