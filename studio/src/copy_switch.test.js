import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ filesExist: vi.fn(), demosNotAsScanned: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./themed_confirm_turn.js', () => ({ confirmInTurn: vi.fn() }));
vi.mock('./queue_progress.js', () => ({ queueProgress: () => null }));

vi.mock('./same_highlight.js', async (original) => {
  const real = await original();
  return { ...real, heldByCopies: vi.fn(real.heldByCopies) };
});

import { createQueueCoveredDemos } from './queue_covered_demos.js';
import { DEMO_JOB, beginDemoJob } from './queue_demo_jobs.js';
import { createReviewLibrary, highlightId, libraryEntry } from './review_library.js';
import { heldByCopies } from './same_highlight.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { recordTake, resolveTake, streakUid } from './take_index.js';
import { showToast } from './toast.js';
import { demoOf, highlightOf } from './test_fixtures/recording_copies.js';

const damage = { read_up_to_secs: 700, bytes_unread: 9_000_000, reason: 'a gap' };
const stickOf = (ks, extra = {}) => demoOf('stick', ks, { file_key: '200-stick', playback_frames: 40000, damage, ...extra });
const wholeOf = (ks, extra = {}) => demoOf('whole', ks, { file_key: '200-whole', ...extra });

function setup(demos, { missing = [], checked = [], inGroup = false, markDirty, outside, scanned = {}, isBroughtIn, lookedUp } = {}) {
  const t = { demos, takes: {}, checked, missing, held: false, logs: [], toasts: [], opened: [], replaced: [], redrawn: [], redrawnLines: [], scans: [], tookBack: 0, refused: [], told: 0 };
  t.copies = createQueueCoveredDemos({
    getDemos: () => t.demos,
    replaceDemos: (next) => { t.demos = next; t.checked = []; markDirty?.(); },
    onMoved: (streaks) => t.redrawnLines.push(...streaks),
    getTakeIndex: () => t.takes,
    isHeld: () => t.held,
    replaceInGroup: (gone, by) => { t.replaced.push([gone.name, by.name]); return inGroup; },
    openDemo: (demo) => t.opened.push(demo.name),
    checkedRows: { get: () => t.checked, set: (paths) => { t.checked = paths; } },
    redrawDemos: (changed) => t.redrawn.push(...changed.map((d) => d.name)),
    disk: {
      exist: async (paths) => { t.onLook?.(); return paths.map((p) => !t.missing.includes(p)); },
      notAsScanned: async () => [],
    },
    ask: vi.fn(),
    toast: (text, type, ms, more) => t.toasts.push({ text, undo: more?.action?.onClick }),
    log: (line) => t.logs.push(line),
    now: () => 0,
    // The better copy at a path outside the project, and what a scan of it reads (`scanned`, by path).
    outside: {
      betterOf: (demo) => (outside && demo === outside.of && !t.refused.length ? { better: { path: outside.path }, worse: 'damaged', repaired: false, outside: true } : null),
      opened: vi.fn(), refuse: (demo, path) => { t.refused.push([demo.name, path]); }, tell: () => { t.told += 1; }, onChange: () => () => {},
    },
    isBroughtIn,
    lookedUp,
    // `sameAs`: the row it is a copy of; `afterScan`: what the user answers about that.
    scan: async ([path], { besides, settle }) => {
      t.scans.push([path, besides.name]);
      const demo = scanned[path];
      if (!demo) {
        await settle([], { takeBackMarks: vi.fn(), cancelled: t.cancelled, copies: t.sameAs ? [{ demo: { path }, sameAs: t.sameAs }] : [] });
        t.afterScan?.();
        return true;
      }
      t.demos.push(demo);
      t.onLook?.();
      t.settled = await settle([demo], { takeBackMarks: (n) => { t.tookBack += n; }, cancelled: t.cancelled });
      return true;
    },
    progress: { begin: vi.fn(), end: vi.fn() },
  });
  t.names = () => t.demos.map((d) => d.name);
  t.said = () => t.toasts.at(-1).text;
  return t;
}

const marked = (k, extra) => highlightOf(k, extra);

describe('Switch to the better copy (#1584)', () => {
  it('puts it in the damaged one\'s place with the work, opens it and says so', async () => {
    const stick = stickOf([marked(1, { curation: 'Keep', notes: 'nice' }), marked(2, { curation: 'Skip' })]);
    const whole = wholeOf([1, 2, 3]);
    const t = setup([stick, whole], { checked: [stick.path] });
    recordTake(t.takes, 's/take1', [streakUid(stick.path, stick.streaks[0])]);
    expect(await t.copies.switchCopy(stick)).toBe(true);
    expect(t.names()).toEqual(['whole.dem']);
    expect(whole.streaks.map((s) => [s.curation, s.notes])).toEqual([['Keep', 'nice'], ['Skip', undefined], [undefined, undefined]]);
    expect(resolveTake(t.takes, 's/take1')).toEqual([streakUid(whole.path, whole.streaks[0])]);
    expect(t.checked).toEqual([whole.path]);
    expect(t.opened).toEqual(['whole.dem']);
    expect(t.said()).toBe('Switched to whole.dem. It has 1 more highlight. Your 2 marks and 1 note came along.');
    expect(t.logs).toContain(`[copies] switched on the Demos page: ${stick.path} left the project for ${whole.path}`);
  });

  it('Undo puts all of it back, but for what was changed since', async () => {
    const stick = stickOf([marked(1, { curation: 'Keep', notes: 'nice' }), marked(2, { curation: 'Maybe' })]);
    const whole = wholeOf([1, 2, 3]);
    const other = demoOf('other', [7]);
    const t = setup([other, stick, whole], { checked: [stick.path], inGroup: true });
    recordTake(t.takes, 's/take1', [streakUid(stick.path, stick.streaks[0])]);
    await t.copies.switchCopy(stick);
    whole.streaks[1].curation = 'Skip';
    whole.streaks[2].curation = 'Keep';
    t.checked = [...t.checked, other.path];
    t.toasts.at(-1).undo();
    expect(t.names()).toEqual(['other.dem', 'stick.dem', 'whole.dem']);
    expect(whole.streaks.map((s) => [s.curation, s.notes])).toEqual([[undefined, undefined], ['Skip', undefined], ['Keep', undefined]]);
    expect(resolveTake(t.takes, 's/take1')).toEqual([streakUid(stick.path, stick.streaks[0])]);
    expect(t.checked.toSorted()).toEqual([other.path, stick.path].toSorted());
    expect(t.replaced).toEqual([['stick.dem', 'whole.dem'], ['whole.dem', 'stick.dem']]);
    expect(t.opened).toEqual(['whole.dem', 'stick.dem']);
    // Its lines are drawn with the work as it is again.
    expect(t.redrawnLines.slice(-3)).toEqual(whole.streaks);
  });

  it('Undo leaves a demo group alone that the switch didn\'t touch, and a row ticked since', async () => {
    const stick = stickOf([1]);
    const whole = wholeOf([1, 2]);
    const t = setup([stick, whole]);
    await t.copies.switchCopy(stick);
    t.checked = [whole.path];
    t.toasts.at(-1).undo();
    expect(t.replaced).toEqual([['stick.dem', 'whole.dem']]);
    expect(t.checked).toEqual([whole.path]);
  });

  it('Undo puts a Kill Range and a status back whole or not at all', async () => {
    const stick = stickOf([marked(1, { start_index: 1, end_index: 1, status: 'Captured' }), marked(2, { start_index: 1 })]);
    const whole = wholeOf([marked(1, { status: 'Pending', statusByHand: true }), 2]);
    const t = setup([stick, whole]);
    await t.copies.switchCopy(stick);
    const [one, two] = whole.streaks;
    expect([one.start_index, one.end_index, one.status]).toEqual([1, 1, 'Captured']);
    one.end_index = 2;
    one.status = 'Rendered';
    t.toasts.at(-1).undo();
    expect([one.start_index, one.end_index, one.status, one.statusByHand]).toEqual([1, 2, 'Rendered', undefined]);
    expect([two.start_index, two.end_index]).toEqual([0, 2]);
  });

  it('Undo of one switch gives its take back after another switch to the same copy', async () => {
    const first = stickOf([1]);
    const second = { ...stickOf([2]), path: 'C:\\demos\\second.dem', name: 'second.dem' };
    const whole = wholeOf([1, 2, 3]);
    const t = setup([first, second, whole]);
    recordTake(t.takes, 's/take1', [streakUid(first.path, first.streaks[0])]);
    recordTake(t.takes, 's/take2', [streakUid(second.path, second.streaks[0])]);
    await t.copies.switchCopy(first);
    await t.copies.switchCopy(second);
    t.toasts[0].undo();
    expect(resolveTake(t.takes, 's/take1')).toEqual([streakUid(first.path, first.streaks[0])]);
    expect(resolveTake(t.takes, 's/take2')).toEqual([streakUid(whole.path, whole.streaks[1])]);
  });

  it('Undo leaves the saved Review marks as they were: the two copies share them', async () => {
    const key = { source_key: '200-same' };
    const stick = stickOf([marked(1, key)]);
    const whole = wholeOf([marked(1, key)]);
    const saved = {};
    let library = null;
    const t = setup([stick, whole], { markDirty: () => library.sync() });
    library = createReviewLibrary({
      getDemos: () => t.demos, hasProjectFile: () => false, onBroughtIn: vi.fn(), ask: vi.fn(), saveDelayMs: 0, log: vi.fn(),
      bridge: { get: async () => ({}), update: async (_, __, entries) => { Object.assign(saved, entries); } },
    });
    await library.sync();
    stick.streaks[0].curation = 'Keep';
    library.sync();
    await t.copies.switchCopy(stick);
    t.toasts.at(-1).undo();
    await library.flush();
    expect(whole.streaks[0].curation).toBeUndefined();
    expect(Object.values(saved).map((entry) => entry?.curation)).toEqual(['Keep']);
  });

  it('Undo leaves the project alone once the demos in it changed, or while they are in use', async () => {
    const stick = stickOf([1]);
    const whole = wholeOf([1, 2]);
    const t = setup([stick, whole]);
    await t.copies.switchCopy(stick);
    const { undo } = t.toasts.at(-1);
    t.held = true;
    undo();
    expect(t.said()).toBe('Not now: a batch, a review, a split or a repair is using these demos. Press Undo once it has ended.');
    expect(t.names()).toEqual(['whole.dem']);
    t.held = false;
    const again = t.toasts.at(-1).undo;
    again();
    expect(t.names()).toEqual(['stick.dem', 'whole.dem']);
    t.demos = [demoOf('elsewhere', [5])];
    undo();
    expect(t.said()).toBe("It can't be undone any more: the demos in the project changed.");
    expect(t.names()).toEqual(['elsewhere.dem']);
  });

  it('keeps the other copy\'s own answer, and says so', async () => {
    const stick = stickOf([marked(1, { curation: 'Keep' })]);
    const whole = wholeOf([marked(1, { curation: 'Skip' })]);
    const t = setup([stick, whole]);
    await t.copies.switchCopy(stick);
    expect(whole.streaks[0].curation).toBe('Skip');
    expect(t.said()).toContain("didn't move over, because the copy that stays has its own");
  });

  it('brings work a damaged demo\'s last scan couldn\'t match, and Undo takes it back', async () => {
    const aside = { ...marked(3, { curation: 'Keep' }), source_key: '200-stick' };
    const stick = stickOf([1], { setAside: [aside] });
    const whole = wholeOf([1, 2, 3]);
    const t = setup([stick, whole]);
    expect(await t.copies.switchCopy(stick)).toBe(true);
    expect(whole.streaks[2].curation).toBe('Keep');
    expect(t.toasts).toHaveLength(1);
    t.toasts[0].undo();
    expect(whole.streaks[2].curation).toBeUndefined();
    expect(stick.setAside).toEqual([aside]);
  });

  it('Undo leaves alone what was set aside, and a take rendered again, since', async () => {
    const aside = { ...marked(9, { curation: 'Keep' }), source_key: '200-stick' };
    const stick = stickOf([1]);
    const whole = wholeOf([1, 2, 3]);
    const t = setup([stick, whole]);
    recordTake(t.takes, 's/take1', [streakUid(stick.path, stick.streaks[0])]);
    await t.copies.switchCopy(stick);
    whole.setAside = [aside];
    t.takes['s/take1'] = [streakUid(whole.path, whole.streaks[1])];
    t.toasts[0].undo();
    expect(whole.setAside).toEqual([aside]);
    expect(resolveTake(t.takes, 's/take1')).toEqual([streakUid(whole.path, whole.streaks[1])]);
  });

  it('switches nothing while work on it would have nowhere to go, or the files or the demos are not free', async () => {
    const lost = { ...marked(9, { curation: 'Keep' }), source_key: '200-stick' };
    const lacking = setup([stickOf([1], { setAside: [lost] }), wholeOf([1, 2])]);
    expect(await lacking.copies.switchCopy(lacking.demos[0])).toBe(false);
    expect(lacking.said()).toBe("Nothing was switched: stick.dem holds marks or notes from an earlier scan on highlights that whole.dem doesn't have.");

    const gone = setup([stickOf([1]), wholeOf([1, 2])], { missing: ['C:\\demos\\whole.dem'] });
    expect(await gone.copies.switchCopy(gone.demos[0])).toBe(false);
    expect(gone.said()).toBe('Nothing was switched: the file of whole.dem is gone, or changed since it was scanned.');

    const busy = setup([stickOf([1]), wholeOf([1, 2])]);
    busy.onLook = () => { busy.held = true; };
    expect(await busy.copies.switchCopy(busy.demos[0])).toBe(false);
    expect(busy.names()).toEqual(['stick.dem', 'whole.dem']);

    const repairing = setup([stickOf([1]), wholeOf([1, 2])]);
    const endJob = beginDemoJob(repairing.demos[0].path, DEMO_JOB.REPAIR);
    expect(await repairing.copies.switchCopy(repairing.demos[0])).toBe(false);
    expect(repairing.said()).toBe('Not now: this demo is being split or repaired. You can switch once that has ended.');
    endJob();
    const endOther = beginDemoJob(repairing.demos[1].path, DEMO_JOB.SPLIT);
    expect(await repairing.copies.switchCopy(repairing.demos[0])).toBe(false);
    endOther();
  });

  it('says so when the other copy went missing, or this one was kept, while it was being asked', async () => {
    const stick = stickOf([1]);
    const whole = wholeOf([1, 2]);
    const t = setup([stick, whole]);
    expect(t.copies.betterOf(stick)?.better).toBe(whole);
    whole.missing = true;
    await null;
    expect(await t.copies.switchCopy(stick)).toBe(false);
    expect(t.said()).toBe("Nothing was switched: the project doesn't have a better copy of this demo any more.");
    whole.missing = false;
    await null;
    t.onLook = () => { t.copies.keepCopy(stick); };
    expect(await t.copies.switchCopy(stick)).toBe(false);
    expect(t.names()).toEqual(['stick.dem', 'whole.dem']);
  });

  it('compares the highlights once for a whole list, however often it is drawn', async () => {
    const demos = [stickOf([1, 2]), wholeOf([1, 2, 3]), demoOf('other', [7])];
    const t = setup(demos);
    heldByCopies.mockClear();
    for (let draw = 0; draw < 3; draw++) {
      demos.forEach((demo) => t.copies.betterOf(demo));
      await null;
    }
    expect(heldByCopies).toHaveBeenCalledTimes(1);
    t.demos = demos.slice(1);
    expect(t.copies.betterOf(demos[1])).toBeNull();
    expect(heldByCopies).toHaveBeenCalledTimes(2);
  });

  it('asks again once a repair, a rescan or a look at the file changed what the answer goes by', async () => {
    const stick = stickOf([1, 2], { damage: null, file_key: '200-same' });
    const whole = wholeOf([1, 2, 3], { file_key: '200-same' });
    const t = setup([stick, whole]);
    const now = async (change) => { change(); await null; return t.copies.betterOf(stick)?.worse ?? null; };
    expect(await now(() => {})).toBe('shorter');
    expect(await now(() => { stick.playback_frames = 100000; })).toBeNull();
    expect(await now(() => { stick.damage = damage; })).toBe('damaged');
    expect(await now(() => { stick.damage = null; stick.playback_frames = 40000; })).toBe('shorter');
    expect(await now(() => { stick.file_tail = 'a'; whole.file_tail = 'b'; })).toBeNull();
  });
});

describe('Keep this one', () => {
  it('is saved in the project, and the better copy isn\'t said again', async () => {
    const stick = stickOf([1]);
    const t = setup([stick, wholeOf([1, 2])]);
    expect(t.copies.betterOf(stick).better.name).toBe('whole.dem');
    await t.copies.keepCopy(stick);
    expect(t.copies.betterOf(stick)).toBeNull();
    expect(t.copies.getKept()).toEqual(['200-stick']);
    expect(t.redrawn).toEqual(['stick.dem']);
  });
});

describe('Switch to a better copy that is not in the project (#1584)', () => {
  const E = 'E:\\old\\whole.dem';
  const bring = (stick, whole, extra = {}) => {
    whole.path = E;
    return setup([demoOf('other', [7]), stick], { outside: { of: stick, path: E }, scanned: { [E]: whole }, ...extra });
  };

  it('scans it, then puts it in the place of the damaged one with the work, and Undo takes it out again', async () => {
    const stick = stickOf([marked(1, { curation: 'Keep' })]);
    const whole = wholeOf([1, 2]);
    const t = bring(stick, whole);
    expect(await t.copies.switchCopy(stick)).toBe(true);
    expect(t.scans).toEqual([[E, 'stick.dem']]);
    expect(t.names()).toEqual(['other.dem', 'whole.dem']);
    expect(whole.streaks[0].curation).toBe('Keep');
    expect(t.settled.replaced.map((p) => p.demo)).toEqual([stick]);
    expect(t.said()).toBe('Switched to whole.dem. It has 1 more highlight. Your 1 mark came along.');
    // The scan opens it.
    expect(t.opened).toEqual([]);
    t.toasts.at(-1).undo();
    expect(t.names()).toEqual(['other.dem', 'stick.dem']);
    expect(t.opened).toEqual(['stick.dem']);
  });

  it('Undo keeps it beside the damaged one once it was marked', async () => {
    const stick = stickOf([1]);
    const whole = wholeOf([1, 2]);
    const t = bring(stick, whole);
    await t.copies.switchCopy(stick);
    whole.streaks[1].curation = 'Keep';
    t.toasts.at(-1).undo();
    expect(t.names()).toEqual(['other.dem', 'stick.dem', 'whole.dem']);
  });

  describe('with saved marks on the copy that came in', () => {
    // review_library.js itself, with a note saved for the first highlight and a mark for the second.
    // The scan goes on in the turn that has it look them up, as queue_scan.js does.
    async function broughtWithMarks(change = () => {}, { ask = null } = {}) {
      const stick = stickOf([marked(1, { curation: 'Keep', notes: 'mine' })]);
      const whole = wholeOf([1, 2]);
      [stick, whole].forEach((d) => d.streaks.forEach((s) => { s.source_key = d.file_key; }));
      const saved = wholeOf([1, 2]).streaks;
      Object.assign(saved[0], { notes: 'saved note' });
      Object.assign(saved[1], { curation: 'Keep' });
      const store = { '200-whole': { highlights: Object.fromEntries(saved.map((s) => [highlightId(s), libraryEntry(s)])) } };
      const bridge = {
        get: async (keys) => Object.fromEntries(keys.filter((k) => store[k]).map((k) => [k, structuredClone(store[k])])),
        update: async (key, name, entries) => { store[key] = { highlights: { ...store[key]?.highlights, ...structuredClone(entries) } }; },
      };
      let t = null;
      const library = createReviewLibrary({ getDemos: () => t.demos, hasProjectFile: () => !!ask, ask, bridge, saveDelayMs: 0, log: () => {} });
      t = bring(stick, whole, { isBroughtIn: library.isBroughtIn, lookedUp: library.lookedUp, markDirty: () => library.sync() });
      library.noteLoaded();
      t.onLook = () => { library.sync(); };
      await t.copies.switchCopy(stick);
      const came = ask && !(await ask()) ? [['Keep', 'mine'], [undefined, undefined]] : [['Keep', expect.stringMatching(/saved note[^]*mine/)], ['Keep', undefined]];
      expect(whole.streaks.map((s) => [s.curation, s.notes])).toEqual(came);
      library.sync();
      await library.flush();
      expect(store['200-whole'].highlights[highlightId(saved[0])].notes).toMatch(/mine/);
      change(whole.streaks[1], t);
      t.toasts.findLast((toast) => toast.undo).undo();
      await library.flush();
      return { names: t.names(), notes: Object.values(store['200-whole'].highlights).map((e) => [e?.curation, e?.notes]) };
    }

    it('Undo takes it out again, and they are saved as they were', async () => {
      expect(await broughtWithMarks()).toEqual({ names: ['other.dem', 'stick.dem'], notes: [[undefined, 'saved note'], ['Keep', undefined]] });
    });

    it('waits for the answer when the user is asked about them, and then opens it', async () => {
      for (const yes of [true, false]) {
        const done = await broughtWithMarks((streak, t) => expect(t.opened).toEqual(['whole.dem']), { ask: async () => yes });
        expect(done.names).toEqual(['other.dem', 'stick.dem']);
        if (yes) expect(done.notes).toEqual([[undefined, 'saved note'], ['Keep', undefined]]);
      }
    });

    it('lets the scan end meanwhile, and does nothing once the demos are in use or the copy is gone', async () => {
      const stick = stickOf([1]);
      const ways = [
        [() => {}, ['other.dem', 'whole.dem'], ['whole.dem'], /^Switched to whole\.dem/],
        [(t) => { t.held = true; }, ['other.dem', 'stick.dem', 'whole.dem'], [], /^Not now: a batch/],
        [(t) => { t.demos = t.demos.filter((d) => d.name !== 'whole.dem'); }, ['other.dem', 'stick.dem'], ['stick.dem'], /^Nothing was switched/],
        [(t) => { t.demos = t.demos.filter((d) => d !== stick); }, ['other.dem'], [], /^Nothing was switched: the demo left/],
      ];
      for (const [meanwhile, names, opened, said] of ways) {
        let answer = null;
        const t = bring(stick, wholeOf([1, 2]), { lookedUp: async () => ({ answered: new Promise((resolve) => { answer = resolve; }) }) });
        const run = t.copies.switchCopy(stick);
        await vi.waitFor(() => expect(t.settled).toEqual({ leftOut: [], replaced: [] }));
        expect([t.names(), t.toasts]).toEqual([['other.dem', 'stick.dem', 'whole.dem'], []]);
        meanwhile(t);
        answer();
        expect(await run).toBe(names.length === 2 && !names.includes('stick.dem'));
        expect([t.names(), t.opened, t.refused]).toEqual([names, opened, []]);
        expect(t.said()).toMatch(said);
      }
    });

    it('says nothing in another project opened meanwhile', async () => {
      const stick = stickOf([1]);
      let answer = null;
      const t = bring(stick, wholeOf([1, 2]), { lookedUp: async () => ({ answered: new Promise((resolve) => { answer = resolve; }) }) });
      const run = t.copies.switchCopy(stick);
      await vi.waitFor(() => expect(t.settled).toBeDefined());
      t.demos = [demoOf('else', [3])];
      answer();
      expect(await run).toBe(false);
      expect([t.names(), t.toasts, t.opened]).toEqual([['else.dem'], [], []]);
    });

    it('takes neither out when the copy left while its marks were looked up', async () => {
      const stick = stickOf([], { damage: null });
      const t = bring(stick, wholeOf([1, 2]), { lookedUp: async () => { t.demos = t.demos.filter((d) => d.name !== 'whole.dem'); return null; } });
      expect(await t.copies.switchCopy(stick)).toBe(false);
      expect([t.names(), t.refused]).toEqual([['other.dem', 'stick.dem'], []]);
    });

    it('Undo leaves the marks saved that the two share, having one size and start', async () => {
      const stick = stickOf([marked(1, { curation: 'Keep', notes: 'mine' })]);
      const whole = wholeOf([1, 2]);
      [stick, whole].forEach((d) => d.streaks.forEach((s) => { s.source_key = '200-same'; }));
      const saved = new Map([[highlightId(stick.streaks[0]), libraryEntry(stick.streaks[0])]]);
      const bridge = {
        get: async () => ({ '200-same': { highlights: structuredClone(Object.fromEntries(saved)) } }),
        update: async (key, name, entries) => Object.entries(entries).forEach(([id, entry]) => (entry ? saved.set(id, structuredClone(entry)) : saved.delete(id))),
      };
      let t = null;
      const library = createReviewLibrary({ getDemos: () => t.demos, bridge, saveDelayMs: 0, log: () => {} });
      t = bring(stick, whole, { isBroughtIn: library.isBroughtIn, lookedUp: library.lookedUp, markDirty: () => library.sync() });
      library.noteLoaded();
      t.onLook = () => { library.sync(); };
      expect(await t.copies.switchCopy(stick)).toBe(true);
      await library.flush();
      t.toasts.at(-1).undo();
      await library.flush();
      expect(t.names()).toEqual(['other.dem', 'stick.dem']);
      expect([...saved.values()]).toEqual([expect.objectContaining({ curation: 'Keep', notes: 'mine' })]);
    });

    it('says which demos got saved marks only when the copy stays (#2273)', async () => {
      const heard = async (whole) => {
        const stick = stickOf([1]);
        [stick, whole].forEach((d) => d.streaks.forEach((s) => { s.source_key = d.file_key; }));
        const saved = { ...wholeOf([1]).streaks[0], curation: 'Keep' };
        const bridge = {
          get: async (keys) => (keys.includes('200-whole') ? { '200-whole': { highlights: { [highlightId(saved)]: libraryEntry(saved) } } } : {}),
          update: async () => {},
        };
        let t = null;
        const library = createReviewLibrary({ getDemos: () => t.demos, bridge, saveDelayMs: 0, log: () => {}, settled: () => t.copies.settled() });
        t = bring(stick, whole, { isBroughtIn: library.isBroughtIn, lookedUp: library.lookedUp });
        library.noteLoaded();
        t.onLook = () => { library.sync(); };
        showToast.mockClear();
        await t.copies.switchCopy(stick);
        await new Promise((resolve) => { setTimeout(resolve, 5); });
        expect(whole.streaks[0].curation).toBe('Keep');
        return showToast.mock.calls.map(([text]) => text);
      };
      expect(await heard(wholeOf([1, 2], { damage }))).toEqual([]);
      expect(await heard(wholeOf([1, 2]))).toEqual(['Brought in your saved Review marks: 1 highlight in whole.dem.']);
    });

    it('Undo keeps it once one of them has other work', async () => {
      const works = [{ curation: 'Maybe' }, { clipName: 'opener' }, { selected: true }, { status: HIGHLIGHT_STATUS.CAPTURED }, { notes: 'new' }];
      for (const work of works) {
        const { names } = await broughtWithMarks((streak) => Object.assign(streak, work));
        expect([work, names]).toEqual([work, ['other.dem', 'stick.dem', 'whole.dem']]);
      }
    });
  });

  it('says it once when the project has that very demo and its file is missing', async () => {
    const stick = stickOf([1]);
    const away = wholeOf([1, 2], { missing: true });
    const t = setup([away, stick], { outside: { of: stick, path: E } });
    t.sameAs = away;
    expect(await t.copies.switchCopy(stick)).toBe(false);
    expect(t.said()).toBe('Nothing was switched: whole.dem is the same demo as whole.dem in the project, whose file is missing.');
    expect(t.refused).toEqual([['stick.dem', E]]);
    expect(t.copies.betterOf(stick)).toBeNull();
  });

  it('switches to that row once the user points it at the file', async () => {
    const stick = stickOf([marked(1, { curation: 'Keep' })]);
    const away = wholeOf([1, 2], { missing: true });
    const t = setup([away, stick], { outside: { of: stick, path: E } });
    t.sameAs = away;
    t.afterScan = () => Object.assign(away, { path: E, missing: false });
    expect(await t.copies.switchCopy(stick)).toBe(true);
    expect(t.names()).toEqual(['whole.dem']);
    expect(away.streaks[0].curation).toBe('Keep');
    expect(t.refused).toEqual([]);
  });

  it('puts the whole demo in the place of a repaired copy, which is a little longer', async () => {
    const repaired = demoOf('stick_repaired', [1, 2], { file_key: '200-r', playback_frames: 104000 });
    const whole = wholeOf([1, 2, 3]);
    const t = bring(repaired, whole);
    expect(await t.copies.switchCopy(repaired)).toBe(true);
    expect(t.names()).toEqual(['other.dem', 'whole.dem']);
  });

  it('adds nothing when its scan shows that it is no better, and leaves the project as saved', async () => {
    const stick = stickOf([1]);
    const damagedToo = bring(stick, wholeOf([1, 2], { damage }));
    expect(await damagedToo.copies.switchCopy(stick)).toBe(false);
    expect(damagedToo.names()).toEqual(['other.dem', 'stick.dem']);
    expect(damagedToo.said()).toBe("Nothing was switched: whole.dem turned out to be damaged too, so it wasn't added.");
    expect(damagedToo.settled.leftOut.map((p) => p.keepers)).toEqual([[stick]]);
    expect([damagedToo.tookBack, damagedToo.refused, damagedToo.told]).toEqual([1, [['stick.dem', E]], 1]);

    const another = bring(stick, wholeOf([5, 6]));
    expect(await another.copies.switchCopy(stick)).toBe(false);
    expect(another.said()).toBe("Nothing was switched: whole.dem turned out not to be better than this demo, so it wasn't added.");
  });

  it('says so when the scan added nothing, or the demo is in use or left meanwhile', async () => {
    const stick = stickOf([1]);
    const unread = bring(stick, wholeOf([1, 2]), { scanned: {} });
    expect(await unread.copies.switchCopy(stick)).toBe(false);
    expect(unread.said()).toBe("Nothing was switched: the scan didn't add whole.dem.");
    unread.cancelled = true;
    expect(await unread.copies.switchCopy(unread.demos[1])).toBe(false);
    expect(unread.said()).toBe('Nothing was switched: the scan was cancelled.');

    const held = bring(stick, wholeOf([1, 2]));
    held.held = true;
    expect(await held.copies.switchCopy(stick)).toBe(false);
    expect(held.scans).toEqual([]);

    const heldLater = bring(stick, wholeOf([1, 2]));
    heldLater.onLook = () => { heldLater.held = true; };
    expect(await heldLater.copies.switchCopy(stick)).toBe(false);
    expect(heldLater.names()).toEqual(['other.dem', 'stick.dem']);

    const left = bring(stick, wholeOf([1, 2]));
    left.onLook = () => { left.demos = left.demos.filter((d) => d !== stick); };
    expect(await left.copies.switchCopy(stick)).toBe(false);
    expect(left.names()).toEqual(['other.dem']);
    expect(left.tookBack).toBe(1);
    expect(left.said()).toBe("Nothing was switched: the demo left the project while whole.dem was scanned, so whole.dem wasn't added.");

    // A scan's Cancel comes too late for the one demo it reads.
    const cancelled = bring(stick, wholeOf([1, 2]));
    cancelled.cancelled = true;
    expect(await cancelled.copies.switchCopy(stick)).toBe(false);
    expect(cancelled.names()).toEqual(['other.dem', 'stick.dem']);
    expect(cancelled.said()).toBe('Nothing was switched: the scan was cancelled.');
    // Only one that is no better isn't said again.
    expect([held, heldLater, left, cancelled].map((t) => t.refused)).toEqual([[], [], [], []]);
  });

  it('switches a demo cut off, or short, before its first highlight: the recording says it is the same one', async () => {
    for (const stick of [stickOf([], { file_key: '90-stick', lost_directory: true, damage: { ...damage, bytes_unread: 500 } }), stickOf([], { file_key: '90-stick', damage: null })]) {
      const t = bring(stick, wholeOf([1, 2]));
      expect(await t.copies.switchCopy(stick)).toBe(true);
      expect(t.names()).toEqual(['other.dem', 'whole.dem']);
    }
    const damagedToo = bring(stickOf([], { file_key: '90-stick' }), wholeOf([], { damage }));
    expect(await damagedToo.copies.switchCopy(damagedToo.demos[1])).toBe(false);
  });

  it('a second press while it scans is the same switch', async () => {
    const stick = stickOf([1]);
    const t = bring(stick, wholeOf([1, 2]));
    const [first, second] = [t.copies.switchCopy(stick), t.copies.switchCopy(stick)];
    expect(t.copies.isSwitching(stick)).toBe(true);
    expect(await Promise.all([first, second])).toEqual([true, true]);
    expect(t.scans).toHaveLength(1);
    expect(t.copies.isSwitching(stick)).toBe(false);
  });

  it('is not said of a demo the user keeps, and one in the project comes first', () => {
    const stick = stickOf([1]);
    const t = bring(stick, wholeOf([1, 2]));
    expect(t.copies.betterOf(stick).outside).toBe(true);
    t.copies.keepCopy(stick);
    expect(t.copies.betterOf(stick)).toBeNull();
    const here = wholeOf([1, 2]);
    const both = setup([stick, here], { outside: { of: stick, path: E } });
    expect(both.copies.betterOf(stick).better).toBe(here);
  });
});
