import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ reviewLibraryGet: vi.fn(), reviewLibraryUpdate: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn(async () => true), isThemedConfirmOpen: vi.fn(() => false) }));

import {
  createReviewLibrary, demoKey, highlightId, libraryEntry, matchSavedMarks, UNSAVED_ANSWER, workSignature,
} from './review_library.js';
import { applyReviewAnswer } from './review_queue.js';
import { streakUid } from './take_index.js';
import { STRINGS } from './strings.js';
import { showToast } from './toast.js';
import { isThemedConfirmOpen, themedConfirm } from './themed_confirm.js';

const KEY = '123456:abcdef';
const hl = (kills, extra = {}) => ({
  player_index: 3,
  target_player: 'm00cat',
  steam_id: '76561197972576011',
  source_key: KEY,
  kills,
  victims: kills.map((k) => `shot with ${k[2]}`),
  ...extra,
});
const KILLS_A = [[100, 1, 'K98'], [200, 3, 'K98'], [300, 5, 'BAR']];
const KILLS_B = [[900, 20, 'Grenade'], [1000, 22, 'Colt']];
const demo = (path, streaks) => ({ path, streaks });

/** A library held in memory, the shape review_library.rs keeps. */
function memoryBridge() {
  const demos = {};
  return {
    demos,
    get: vi.fn(async (keys) => Object.fromEntries(keys.filter((k) => demos[k]).map((k) => [k, demos[k]]))),
    update: vi.fn(async (key, name, changes) => {
      const d = demos[key] || (demos[key] = { name, highlights: {} });
      Object.entries(changes).forEach(([id, e]) => { if (e) d.highlights[id] = e; else delete d.highlights[id]; });
      if (Object.keys(d.highlights).length === 0) delete demos[key];
    }),
  };
}

describe('what the library keeps of a highlight', () => {
  it('keys a demo on its contents and a highlight on its kills, not on the path', () => {
    const s = hl(KILLS_A);
    expect(demoKey(demo('C:/a.dem', [s]))).toBe(KEY);
    expect(demoKey(demo('C:/old.dem', [{ kills: [] }]))).toBeNull();
    expect(highlightId(s)).toBe('3#100#300');
  });

  it('keeps the mark, note and Kill Range, and nothing for a highlight with none', () => {
    expect(libraryEntry(hl(KILLS_A))).toBeNull();
    expect(libraryEntry(hl(KILLS_A, { selected: true, status: 'Captured' }))).toBeNull();
    const entry = libraryEntry(hl(KILLS_A, { curation: 'Keep', notes: 'nice', start_index: 1 }));
    expect(entry).toMatchObject({ curation: 'Keep', notes: 'nice', start_index: 1, end_index: 2, kills: KILLS_A, steam_id: '76561197972576011' });
    expect(entry.status).toBeUndefined();
    // Only a scan that kept the tags' facts can say which of them it has.
    expect(entry.tag_kinds).toBeUndefined();
    const facts = { headshots: ['no', 'yes', 'no'], through: [null, 'wall', null], shots: [null, null, null] };
    expect(libraryEntry(hl(KILLS_A, { curation: 'Keep', ...facts })).tag_kinds).toEqual(['wallshot', 'headshot']);
    expect(workSignature(hl(KILLS_A))).toBe('');
  });
});

describe('finding saved marks on a demo scanned again', () => {
  it('finds them on a copy under another name, by its kills', () => {
    const saved = { highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Maybe', notes: 'look again' })) } };
    const target = hl(KILLS_A);
    const { previous, carried } = matchSavedMarks(saved, demo('D:/renamed.dem', [target, hl(KILLS_B)]));
    expect(carried).toHaveLength(1);
    expect(carried[0].to).toBe(target);
    expect(previous.path).toBe('D:/renamed.dem');
  });

  it("never covers the demo's own work", () => {
    const saved = { highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Skip' })) } };
    const { carried } = matchSavedMarks(saved, demo('C:/a.dem', [hl(KILLS_A, { curation: 'Keep' })]));
    expect(carried).toEqual([]);
  });
});

describe('createReviewLibrary', () => {
  const setup = ({ demos, project = false, ask = vi.fn(async () => true), bridge = memoryBridge(), isQuiet, log = vi.fn(), askUnsaved } = {}) => {
    const queue = { demos: demos || [] };
    const onBroughtIn = vi.fn();
    const library = createReviewLibrary({
      getDemos: () => queue.demos,
      hasProjectFile: () => project,
      onBroughtIn,
      bridge,
      ask,
      askUnsaved,
      saveDelayMs: 0,
      retryWaitsMs: [0, 0],
      isQuiet,
      log,
    });
    return { queue, library, bridge, onBroughtIn, ask };
  };

  it('saves a review answer given with no project, and only what changed', async () => {
    const a = hl(KILLS_A);
    const b = hl(KILLS_B);
    const d = demo('C:/demos/a.dem', [a, b]);
    const { library, bridge } = setup({ demos: [d] });
    await library.sync(); // the scan that added it
    expect(bridge.update).not.toHaveBeenCalled();

    applyReviewAnswer([d], { demo: d.path, key: streakUid(d.path, a), verdict: 'yes', from: 2, to: 3, note: 'triple' });
    library.sync();
    await library.flush();
    expect(bridge.update).toHaveBeenCalledTimes(1);
    expect(bridge.update).toHaveBeenCalledWith(KEY, 'a.dem', { '3#100#300': expect.objectContaining({ curation: 'Keep', notes: 'triple', start_index: 1 }) });

    library.sync();
    await library.flush();
    expect(bridge.update).toHaveBeenCalledTimes(1);
  });

  it('lookedUp waits for saved marks to be on the new demos (#1963)', async () => {
    const bridge = memoryBridge();
    bridge.demos[KEY] = { name: 'a.dem', highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Keep' })) } };
    const target = hl(KILLS_A);
    const { library } = setup({ demos: [demo('C:/a.dem', [target])], bridge });
    expect(await library.lookedUp()).toBeNull();
    library.sync();
    expect(await library.lookedUp()).toBeNull();
    expect(target.curation).toBe('Keep');
  });

  it('lookedUp does not wait for the user: it hands back the answer to come', async () => {
    const bridge = memoryBridge();
    bridge.demos[KEY] = { name: 'a.dem', highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Keep' })) } };
    let answer;
    const target = hl(KILLS_A);
    const { library } = setup({ demos: [demo('C:/a.dem', [target])], bridge, project: true, ask: () => new Promise((r) => { answer = r; }) });
    library.sync();
    const asking = await library.lookedUp();
    expect(target.curation).toBeUndefined();
    answer(true);
    await asking.answered;
    expect(target.curation).toBe('Keep');
    expect(await library.lookedUp()).toBeNull();
  });

  it('tells the question whether its demos are still in the queue', async () => {
    const bridge = memoryBridge();
    bridge.demos[KEY] = { name: 'a.dem', highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Keep' })) } };
    const demos = [demo('C:/a.dem', [hl(KILLS_A)])];
    const seen = [];
    const { library } = setup({ demos, bridge, project: true, ask: async (_plans, _n, stillWanted) => { seen.push(stillWanted()); demos.length = 0; seen.push(stillWanted()); return null; } });
    await library.sync();
    expect(seen).toEqual([true, false]);
  });

  it('knows a highlight whose marks are as they were brought in, until they change', async () => {
    const bridge = memoryBridge();
    bridge.demos[KEY] = { name: 'a.dem', highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Keep' })) } };
    const target = hl(KILLS_A);
    const { library } = setup({ demos: [demo('C:/a.dem', [target])], bridge });
    expect(library.isBroughtIn(target)).toBe(false);
    await library.sync();
    expect(library.isBroughtIn(target)).toBe(true);
    target.curation = 'Skip';
    expect(library.isBroughtIn(target)).toBe(false);
  });

  it('lookedUp ends when the library cannot be read', async () => {
    const bridge = { ...memoryBridge(), get: async () => { throw new Error('locked'); } };
    const { library } = setup({ demos: [demo('C:/a.dem', [hl(KILLS_A)])], bridge });
    library.sync();
    expect(await library.lookedUp()).toBeNull();
  });

  it('removes a highlight whose mark was cleared', async () => {
    const a = hl(KILLS_A);
    const d = demo('C:/demos/a.dem', [a]);
    const { library, bridge } = setup({ demos: [d] });
    await library.sync();
    a.curation = 'Keep';
    library.sync();
    await library.flush();
    delete a.curation;
    library.sync();
    await library.flush();
    expect(bridge.demos).toEqual({});
  });

  it('a mark cleared on one of two copies of a file is saved as the other has it, and removed once neither has', async () => {
    const [a, b] = [hl(KILLS_A), hl(KILLS_A)];
    const stranger = hl(KILLS_A, { source_key: '9:other', curation: 'Maybe' });
    const { library, bridge } = setup({ demos: [demo('C:/demos/c.dem', [stranger]), demo('C:/demos/a.dem', [a]), demo('C:/demos/b.dem', [b])] });
    await library.sync();
    const save = async () => { library.sync(); await library.flush(); return bridge.demos[KEY]?.highlights['3#100#300']?.curation; };
    a.curation = 'Skip';
    b.curation = 'Keep';
    await save();
    delete a.curation;
    expect(await save()).toBe('Keep');
    delete b.curation;
    expect(await save()).toBeUndefined();
  });

  it('brings saved marks onto a copy a later scan adds, with no project, without asking', async () => {
    const bridge = memoryBridge();
    bridge.demos[KEY] = { name: 'a.dem', highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Skip', notes: 'whiff' })) } };
    const target = hl(KILLS_A);
    const { library, onBroughtIn, ask } = setup({ demos: [demo('E:/copy.dem', [target])], bridge });
    const outcome = await library.sync();
    expect(ask).not.toHaveBeenCalled();
    expect(outcome.brought).toBe(1);
    expect(target).toMatchObject({ curation: 'Skip', notes: 'whiff' });
    expect(onBroughtIn).toHaveBeenCalledWith([target]);
    // Not written back: it came from the library.
    library.sync();
    await library.flush();
    expect(bridge.update).not.toHaveBeenCalled();
  });

  it('asks first in an open project, and "Not now" changes nothing', async () => {
    const bridge = memoryBridge();
    bridge.demos[KEY] = { name: 'a.dem', highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Keep' })) } };
    const target = hl(KILLS_A);
    const ask = vi.fn(async () => false);
    const { library, onBroughtIn } = setup({ demos: [demo('C:/a.dem', [target])], bridge, project: true, ask });
    const outcome = await library.sync();
    expect(ask).toHaveBeenCalledWith([expect.objectContaining({ carried: [expect.anything()] })], 1, expect.any(Function));
    expect(outcome.brought).toBe(0);
    expect(target.curation).toBeUndefined();
    expect(onBroughtIn).not.toHaveBeenCalled();
  });

  it("doesn't offer anything for a loaded project's demos", async () => {
    const bridge = memoryBridge();
    bridge.demos[KEY] = { name: 'a.dem', highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Keep' })) } };
    const { library, ask } = setup({ demos: [demo('C:/a.dem', [hl(KILLS_A)])], bridge, project: true });
    library.noteLoaded();
    expect(await library.sync()).toBeNull();
    expect(bridge.get).not.toHaveBeenCalled();
    expect(ask).not.toHaveBeenCalled();
  });

  it('a rescan of a queued demo (a new object at the same path) is not offered saved marks (#1663)', async () => {
    const bridge = memoryBridge();
    bridge.demos[KEY] = { name: 'a.dem', highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Keep' })) } };
    const { queue, library, ask } = setup({ demos: [demo('C:/a.dem', [hl(KILLS_A)])], bridge, project: true });
    library.noteLoaded();
    queue.demos = [demo('C:/a.dem', [hl(KILLS_A)])]; // what a rescan puts in its place
    expect(await library.sync()).toBeNull();
    expect(bridge.get).not.toHaveBeenCalled();
    expect(ask).not.toHaveBeenCalled();
    // A demo the scan adds at a new path is still looked up.
    queue.demos = [...queue.demos, demo('E:/copy.dem', [hl(KILLS_A)])];
    expect((await library.sync()).brought).toBe(1);
  });

  it('a demo rewritten in place with other contents is looked up like a new one', async () => {
    const bridge = memoryBridge();
    bridge.demos[KEY] = { name: 'a.dem', highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Keep' })) } };
    const { queue, library } = setup({ demos: [demo('C:/a.dem', [{ ...hl(KILLS_A), source_key: 'old:key' }])], bridge });
    library.noteLoaded();
    queue.demos = [demo('C:/a.dem', [hl(KILLS_A)])];
    expect((await library.sync()).brought).toBe(1);
  });

  it('marks answered after their demos left the queue (another session opened) go nowhere and say nothing', async () => {
    const bridge = memoryBridge();
    bridge.demos[KEY] = { name: 'a.dem', highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Keep' })) } };
    let answer;
    const ask = vi.fn(() => new Promise((resolve) => { answer = resolve; }));
    const target = hl(KILLS_A);
    const log = vi.fn();
    const { queue, library, onBroughtIn } = setup({ demos: [demo('C:/a.dem', [target])], bridge, project: true, ask, log });
    const outcome = library.sync();
    await vi.waitFor(() => expect(ask).toHaveBeenCalled());
    queue.demos = [];
    answer(true);
    expect((await outcome).brought).toBe(0);
    expect(target.curation).toBeUndefined();
    expect(onBroughtIn).not.toHaveBeenCalled();
    expect(log).toHaveBeenCalledWith(STRINGS.REVIEW.libraryGoneLog(1));
  });

  it('looks nothing up while Rescan Recent Sessions runs, and notes those demos', async () => {
    const bridge = memoryBridge();
    bridge.demos[KEY] = { name: 'a.dem', highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Keep' })) } };
    let quiet = true;
    const { queue, library, ask } = setup({ demos: [demo('E:/copy.dem', [hl(KILLS_A)])], bridge, project: true, isQuiet: () => quiet });
    expect(await library.sync()).toBeNull();
    expect(bridge.get).not.toHaveBeenCalled();
    expect(ask).not.toHaveBeenCalled();
    quiet = false;
    expect(await library.sync()).toBeNull(); // still the same demos: noted, not new
    queue.demos = [...queue.demos, demo('F:/other.dem', [hl(KILLS_A)])];
    expect((await library.sync()).brought).toBe(1);
  });

  it('a highlight-less demo replaced on disk by another recording is told apart by its file key', async () => {
    const bridge = memoryBridge();
    bridge.demos[KEY] = { name: 'a.dem', highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Keep' })) } };
    const { queue, library } = setup({ demos: [{ path: 'C:/a.dem', file_key: 'a', streaks: [] }], bridge });
    library.noteLoaded();
    queue.demos = [{ path: 'C:/a.dem', file_key: 'b', streaks: [hl(KILLS_A)] }];
    expect((await library.sync()).brought).toBe(1);
  });

  it('adding a folder with queued demos and a new one offers only the new one; a demo removed and added again is offered', async () => {
    const bridge = memoryBridge();
    bridge.demos[KEY] = { name: 'a.dem', highlights: { '3#100#300': libraryEntry(hl(KILLS_A, { curation: 'Keep' })) } };
    const { queue, library, ask } = setup({ demos: [demo('C:/old.dem', [hl(KILLS_A)])], bridge, project: true });
    library.noteLoaded();
    queue.demos = [demo('C:/old.dem', [hl(KILLS_A)]), demo('C:/new.dem', [hl(KILLS_A)])];
    await library.sync();
    expect(ask).toHaveBeenCalledTimes(1);
    expect(ask.mock.calls[0][0].map((p) => p.demo.path)).toEqual(['C:/new.dem']);
    queue.demos = queue.demos.filter((d) => d.path !== 'C:/new.dem');
    await library.sync(); // the remove
    queue.demos = [...queue.demos, demo('C:/new.dem', [hl(KILLS_A)])];
    await library.sync();
    expect(ask).toHaveBeenCalledTimes(2);
    expect(ask.mock.calls[1][0].map((p) => p.demo.path)).toEqual(['C:/new.dem']);
  });

  it('a write that starts later waits for the one under way, so the newer mark is the one kept', async () => {
    const a = hl(KILLS_A);
    const other = { ...hl(KILLS_B), source_key: 'other:key' };
    const d1 = demo('C:/demos/a.dem', [a]);
    const d2 = demo('C:/demos/b.dem', [other]);
    const bridge = memoryBridge();
    const inner = bridge.update.getMockImplementation();
    let releaseFirst;
    const firstHeld = new Promise((resolve) => { releaseFirst = resolve; });
    let calls = 0;
    bridge.update.mockImplementation(async (...args) => {
      calls += 1;
      if (calls === 1) await firstHeld; // the other demo's write is slow
      return inner(...args);
    });
    const { library } = setup({ demos: [d2, d1], bridge });
    await library.sync();
    other.curation = 'Keep';
    a.curation = 'Keep';
    library.sync();
    const older = library.flush(); // the other demo, then a = Keep
    a.curation = 'Skip';
    library.sync();
    const newer = library.flush(); // a = Skip
    releaseFirst();
    await Promise.all([older, newer]);
    expect(bridge.demos[KEY].highlights['3#100#300'].curation).toBe('Skip');
  });

  it('a write that fails while Studio runs is tried again with the next change', async () => {
    const a = hl(KILLS_A);
    const b = hl(KILLS_B);
    const d = demo('C:/demos/a.dem', [a, b]);
    const bridge = memoryBridge();
    const inner = bridge.update.getMockImplementation();
    bridge.update.mockImplementationOnce(async () => { throw new Error('locked'); });
    const { library } = setup({ demos: [d], bridge });
    await library.sync();
    a.curation = 'Keep';
    library.sync();
    await vi.waitFor(() => expect(bridge.update).toHaveBeenCalledTimes(1));
    expect(bridge.demos).toEqual({});
    bridge.update.mockImplementation(inner);
    b.notes = 'later';
    library.sync();
    await vi.waitFor(() => expect(bridge.update).toHaveBeenCalledTimes(2));
    expect(bridge.demos[KEY].highlights['3#100#300'].curation).toBe('Keep');
    expect(bridge.demos[KEY].highlights['3#900#1000'].notes).toBe('later');
  });

  describe('the last save, as Studio closes (#2439)', () => {
    const { TRY_AGAIN, GO_ON, KEEP_OPEN } = UNSAVED_ANSWER;
    const answering = (...answers) => {
      const ask = vi.fn();
      answers.forEach((answer) => ask.mockResolvedValueOnce(answer));
      return ask;
    };

    /** A queue with a marked and an unmarked highlight, and a bridge whose next
     *  `failures` writes fail. `inDialog` asks through the themed dialog. */
    async function marked({ failures, inDialog = false, askUnsaved = inDialog ? undefined : answering() }) {
      const a = hl(KILLS_A);
      const b = hl(KILLS_B);
      const bridge = memoryBridge();
      const inner = bridge.update.getMockImplementation();
      const state = { failures };
      bridge.update.mockImplementation(async (...args) => {
        if (state.failures > 0) { state.failures -= 1; throw new Error('locked'); }
        return inner(...args);
      });
      const log = vi.fn();
      const { library } = setup({ demos: [demo('C:/demos/a.dem', [a, b])], bridge, askUnsaved, log });
      await library.sync();
      a.curation = 'Keep';
      library.sync();
      return { a, b, bridge, state, inner, library, askUnsaved, log };
    }
    const savedMarks = (bridge) => Object.values(bridge.demos[KEY]?.highlights || {}).map((e) => e.curation);

    it('tries a failed write again by itself, and asks nothing when that works', async () => {
      const { bridge, library, askUnsaved } = await marked({ failures: 2 });
      expect(await library.flush()).toBe(true);
      expect(savedMarks(bridge)).toEqual(['Keep']);
      expect(askUnsaved).not.toHaveBeenCalled();
      expect(showToast).toHaveBeenCalledWith(STRINGS.REVIEW.LIBRARY_SAVING_TOAST, 'info', expect.any(Number));
    });

    it('says nothing when the first write works', async () => {
      const { library } = await marked({ failures: 0 });
      showToast.mockClear();
      expect(await library.flush()).toBe(true);
      expect(showToast).not.toHaveBeenCalled();
    });

    it('asks once it keeps failing, and Try again waits and tries as often as the first time', async () => {
      const { bridge, library, askUnsaved, log } = await marked({ failures: 5, askUnsaved: answering(TRY_AGAIN) });
      expect(await library.flush()).toBe(true);
      expect(askUnsaved).toHaveBeenCalledTimes(1);
      expect(askUnsaved).toHaveBeenCalledWith(1, expect.objectContaining({ message: 'locked' }), expect.any(Function));
      expect(savedMarks(bridge)).toEqual(['Keep']);
      expect(log).not.toHaveBeenCalled();
    });

    it('Keep Studio open ends the last save and keeps the mark queued', async () => {
      const { bridge, library, log } = await marked({ failures: 3, askUnsaved: answering(KEEP_OPEN) });
      expect(await library.flush()).toBe(false);
      expect(savedMarks(bridge)).toEqual([]);
      expect(log).not.toHaveBeenCalled();
      expect(await library.flush()).toBe(true);
      expect(savedMarks(bridge)).toEqual(['Keep']);
    });

    it('goes on without the mark when told to, and says so in the log', async () => {
      const { bridge, library, log } = await marked({ failures: 4, askUnsaved: answering(GO_ON) });
      showToast.mockClear();
      expect(await library.flush()).toBe(true);
      expect(savedMarks(bridge)).toEqual([]);
      // Around the tries, and around the one more that going on makes.
      expect(showToast).toHaveBeenCalledTimes(2);
      expect(log).toHaveBeenCalledWith(STRINGS.REVIEW.libraryLeftUnsavedLog(1, new Error('locked')));
    });

    it('asks once for the same unsaved marks, and again when another mark joins them', async () => {
      const { b, library, askUnsaved } = await marked({ failures: 99, askUnsaved: answering(GO_ON, KEEP_OPEN) });
      expect(await library.flush()).toBe(true);
      expect(await library.flush()).toBe(true);
      expect(askUnsaved).toHaveBeenCalledTimes(1);
      b.curation = 'Maybe';
      library.sync();
      expect(await library.flush()).toBe(false);
      expect(askUnsaved).toHaveBeenCalledTimes(2);
      expect(askUnsaved.mock.calls[1][0]).toBe(2);
    });

    it('asks again about a mark that was saved after all, then changed back', async () => {
      const { a, state, library, askUnsaved } = await marked({ failures: 4, askUnsaved: answering(GO_ON, KEEP_OPEN) });
      await library.flush();
      for (const mark of ['Skip', 'Keep']) {
        a.curation = mark;
        library.sync();
        if (mark === 'Keep') state.failures = 99;
        await library.flush();
      }
      expect(askUnsaved).toHaveBeenCalledTimes(2);
    });

    it('a mark made while it asks is tried before going on, and counted when it fails', async () => {
      const made = {};
      const askUnsaved = vi.fn(async () => {
        made.b.curation = 'Maybe';
        made.library.sync();
        return GO_ON;
      });
      Object.assign(made, await marked({ failures: 99, askUnsaved }));
      const before = made.bridge.update.mock.calls.length;
      expect(await made.library.flush()).toBe(true);
      expect(made.bridge.update.mock.calls.length - before).toBe(4);
      expect(made.log).toHaveBeenCalledWith(STRINGS.REVIEW.libraryLeftUnsavedLog(2, new Error('locked')));
    });

    it('a mark made while the last save is being written is on disk too before it ends', async () => {
      const { b, bridge, inner, library } = await marked({ failures: 0 });
      let release;
      const held = new Promise((resolve) => { release = resolve; });
      bridge.update.mockImplementationOnce(async (...args) => { await held; return inner(...args); });
      bridge.update.mockImplementationOnce(async (...args) => {
        await new Promise((resolve) => { setTimeout(resolve, 10); });
        return inner(...args);
      });
      const last = library.flush();
      b.curation = 'Maybe';
      library.sync();
      await new Promise((resolve) => { setTimeout(resolve, 5); }); // the timer takes it
      release();
      await last;
      expect(savedMarks(bridge)).toEqual(['Keep', 'Maybe']);
    });

    it('a change made during a try that works is written, not asked about', async () => {
      const { b, bridge, inner, library, askUnsaved } = await marked({ failures: 2 });
      const failing = bridge.update.getMockImplementation();
      bridge.update.mockImplementation(async (...args) => {
        if (bridge.update.mock.calls.length === 3) { b.curation = 'Maybe'; library.sync(); return inner(...args); }
        return failing(...args);
      });
      expect(await library.flush()).toBe(true);
      expect(savedMarks(bridge)).toEqual(['Keep', 'Maybe']);
      expect(askUnsaved).not.toHaveBeenCalled();
    });

    it('nothing is logged as lost when it was saved while the question was open', async () => {
      const setUp = {};
      const askUnsaved = vi.fn(async (_count, _err, stillWanted) => {
        expect(stillWanted()).toBe(true);
        setUp.b.curation = 'Maybe';
        setUp.library.sync();
        await vi.waitFor(() => expect(stillWanted()).toBe(false));
        return GO_ON;
      });
      Object.assign(setUp, await marked({ failures: 3, askUnsaved }));
      expect(await setUp.library.flush()).toBe(true);
      expect(savedMarks(setUp.bridge)).toEqual(['Keep', 'Maybe']);
      expect(setUp.log).not.toHaveBeenCalled();
    });

    it('a second close that takes the failing batch does not let the first one end without it', async () => {
      const { bridge, library } = await marked({ failures: 2 });
      const first = library.flush();
      const second = library.flush();
      await first;
      expect(savedMarks(bridge)).toEqual(['Keep']);
      await second;
    });

    it('a second close while it asks takes the same answer', async () => {
      let answer;
      const askUnsaved = vi.fn(() => new Promise((resolve) => { answer = resolve; }));
      const { library } = await marked({ failures: 99, askUnsaved });
      const closes = [library.flush(), library.flush()];
      await vi.waitFor(() => expect(askUnsaved).toHaveBeenCalled());
      // Long enough for the second close to run out of tries as well.
      await new Promise((resolve) => { setTimeout(resolve, 20); });
      answer(KEEP_OPEN);
      expect(await Promise.all(closes)).toEqual([false, false]);
      expect(askUnsaved).toHaveBeenCalledTimes(1);
    });

    it('a second close still trying when the first is answered ends with it', async () => {
      let answer;
      const askUnsaved = vi.fn(() => new Promise((resolve) => { answer = resolve; }));
      const { library } = await marked({ failures: 99, askUnsaved });
      const first = library.flush();
      await vi.waitFor(() => expect(askUnsaved).toHaveBeenCalled());
      const second = library.flush(); // its own tries would only start now
      answer(KEEP_OPEN);
      expect(await Promise.all([first, second])).toEqual([false, false]);
      expect(askUnsaved).toHaveBeenCalledTimes(1);
    });

    it('asks in the themed dialog, where Cancel and Esc keep Studio open', async () => {
      const { library } = await marked({ failures: 3, inDialog: true });
      themedConfirm.mockResolvedValueOnce(false);
      expect(await library.flush()).toBe(false);
      expect(themedConfirm).toHaveBeenLastCalledWith(STRINGS.REVIEW.libraryUnsavedMessage(1), expect.objectContaining({
        cancelLabel: STRINGS.REVIEW.LIBRARY_KEEP_OPEN,
        choices: [expect.objectContaining({ id: TRY_AGAIN }), expect.objectContaining({ id: GO_ON, destructive: true })],
        details: [{ primary: 'locked' }],
      }));
    });

    it('waits for a question already open to be answered', async () => {
      const { library } = await marked({ failures: 3, inDialog: true });
      themedConfirm.mockClear();
      themedConfirm.mockResolvedValueOnce(GO_ON);
      isThemedConfirmOpen.mockReturnValueOnce(true).mockReturnValueOnce(true);
      await library.flush();
      expect(isThemedConfirmOpen.mock.calls.length).toBeGreaterThanOrEqual(3);
      expect(themedConfirm).toHaveBeenCalledTimes(1);
    });
  });

  it('a demo with no contents key (an older scan) is neither saved nor looked up', async () => {
    const s = { player_index: 0, kills: KILLS_A };
    const d = demo('C:/old.dem', [s]);
    const { library, bridge } = setup({ demos: [d] });
    await library.sync();
    s.curation = 'Keep';
    library.sync();
    await library.flush();
    expect(bridge.get).not.toHaveBeenCalled();
    expect(bridge.update).not.toHaveBeenCalled();
  });
});
