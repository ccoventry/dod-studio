import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ filesExist: vi.fn(), changedDemos: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn() }));
vi.mock('./queue_progress.js', () => ({ queueProgress: () => null }));

import { LEFT_OUT_LINES_MAX, createQueueCoveredDemos } from './queue_covered_demos.js';
import { createReviewLibrary } from './review_library.js';
import { recordTake, resolveTake, streakUid } from './take_index.js';
import { demoOf } from './test_fixtures/recording_copies.js';

const cut = (name, ks, extra = {}) => demoOf(name, ks, { playback_frames: 900, ...extra });

function setup(demos, { missing = [], changed = [], answer = true, checked = [], ...over } = {}) {
  const t = { demos, takeIndex: {}, checked, missing: new Set(missing), changed: new Set(changed), held: false, logs: [], toasts: [], dirty: 0 };
  t.ask = vi.fn(async () => answer);
  t.replaceInGroup = vi.fn();
  t.onMoved = vi.fn();
  t.regroup = vi.fn();
  t.save = vi.fn(async (change) => change());
  t.progress = { begin: vi.fn(() => 'job'), end: vi.fn() };
  t.copies = createQueueCoveredDemos({
    getDemos: () => t.demos,
    // queue_state.js's replace clears the row ticks with the queue.
    replaceDemos: (next) => { t.demos = next; t.checked = []; t.dirty += 1; },
    getTakeIndex: () => t.takeIndex,
    isHeld: () => t.held,
    replaceInGroup: t.replaceInGroup,
    checkedRows: { get: () => t.checked, set: (paths) => { t.checked = paths; } },
    onMoved: t.onMoved,
    regroupMatches: t.regroup,
    markDirty: () => { t.dirty += 1; },
    saveIfOnlyChange: t.save,
    disk: {
      exist: vi.fn(async (paths) => paths.map((p) => !t.missing.has(p))),
      changed: vi.fn(async (entries) => entries.map((e) => e.path).filter((p) => t.changed.has(p))),
    },
    ask: t.ask,
    toast: (text) => t.toasts.push(text),
    log: (line) => t.logs.push(line),
    now: () => 0,
    progress: t.progress,
    ...over,
  });
  t.names = () => t.demos.map((d) => d.name);
  return t;
}

describe('a scan adding demos (settleAdded)', () => {
  it('leaves out a covered demo and names the file it matches', async () => {
    const [full, short] = [demoOf('full', [1, 2]), cut('short', [1])];
    const t = setup([full, short]);
    const { leftOut, replaced } = await t.copies.settleAdded([short]);
    expect(t.names()).toEqual(['full.dem']);
    expect(leftOut.map((p) => p.demo)).toEqual([short]);
    expect(replaced).toEqual([]);
    expect(t.toasts).toEqual(["short.dem wasn't added: all its highlights are in full.dem."]);
    expect(t.logs.join('\n')).toMatch(/not added: C:\\demos\\short\.dem/);
    expect(t.ask).not.toHaveBeenCalled();
  });

  it('replaces the covered demo in the project, with its work, takes, group and tick', async () => {
    const [short, full, other] = [cut('short', [1]), demoOf('full', [1, 2]), demoOf('other', [8])];
    Object.assign(short.streaks[0], { curation: 'Keep', notes: 'nice', status: 'Captured' });
    const t = setup([short, other, full], { checked: [short.path, other.path] });
    recordTake(t.takeIndex, 'session/take', [streakUid(short.path, short.streaks[0])], {});
    await t.copies.settleAdded([full]);
    expect(t.names()).toEqual(['other.dem', 'full.dem']);
    expect(full.streaks[0]).toMatchObject({ curation: 'Keep', notes: 'nice', status: 'Captured' });
    expect(resolveTake(t.takeIndex, 'session/take')).toEqual([streakUid(full.path, full.streaks[0])]);
    expect(t.replaceInGroup).toHaveBeenCalledWith(short, full);
    expect([...t.checked].sort()).toEqual([full.path, other.path]);
    expect(t.onMoved).toHaveBeenCalledWith([full.streaks[0]]);
    expect(t.toasts[0]).toMatch(/full\.dem replaced short\.dem.*Your work on them moved over/);
  });

  it('names the folders when both files have the same name', async () => {
    const full = demoOf('full', [1, 2]);
    const short = cut('full', [1], { path: 'D:\\old\\full.dem', file_key: 'k2' });
    const t = setup([full, short]);
    await t.copies.settleAdded([short]);
    expect(t.toasts[0]).toMatch(/old.*demos/);
  });

  it('replaces nothing in the project while a batch or a review runs, but still leaves out the new one', async () => {
    const [short, full, shorter] = [cut('short', [1]), demoOf('full', [1, 2]), cut('shorter', [2])];
    const t = setup([short, full, shorter]);
    t.held = true;
    await t.copies.settleAdded([full, shorter]);
    expect(t.names()).toEqual(['short.dem', 'full.dem']);
  });

  it('a copy whose file is gone or was replaced on disk holds nothing', async () => {
    for (const how of ['missing', 'changed']) {
      const [full, short] = [demoOf('full', [1, 2]), cut('short', [1])];
      const t = setup([full, short], { [how]: [full.path] });
      await t.copies.settleAdded([short]);
      expect(t.names()).toEqual(['full.dem', 'short.dem']);
    }
  });

  it('does nothing when the disk cannot be asked, and logs it', async () => {
    const [full, short] = [demoOf('full', [1, 2]), cut('short', [1])];
    const t = setup([full, short], { disk: { exist: async () => null, changed: async () => [] } });
    await t.copies.settleAdded([short]);
    expect(t.names()).toEqual(['full.dem', 'short.dem']);
    expect(t.logs).toHaveLength(1);
  });

  it('works out what leaves from the queue as it is after the look at the disk', async () => {
    const [full, short] = [demoOf('full', [1, 2]), cut('short', [1])];
    const t = setup([full, short], {
      // The full demo is removed by hand meanwhile.
      disk: { exist: async (paths) => { t.demos = [short]; return paths.map(() => true); }, changed: async () => [] },
    });
    await t.copies.settleAdded([short]);
    expect(t.names()).toEqual(['short.dem']);
  });

  it('waits for the answer about saved marks, then moves those too', async () => {
    let answered;
    const [full, short] = [demoOf('full', [1, 2]), cut('short', [1])];
    const asking = { answered: new Promise((resolve) => { answered = resolve; }) };
    const t = setup([full, short], { lookedUp: async () => asking });
    expect(await t.copies.settleAdded([short])).toEqual({ leftOut: [], replaced: [] });
    expect(t.names()).toEqual(['full.dem', 'short.dem']);
    short.streaks[0].curation = 'Keep';
    answered();
    await vi.waitFor(() => expect(t.names()).toEqual(['full.dem']));
    expect(full.streaks[0].curation).toBe('Keep');
    await vi.waitFor(() => expect(t.regroup).toHaveBeenCalled());
  });

  it('logs the first demos left out by name and the rest as a count, but never drops work kept out', async () => {
    const n = LEFT_OUT_LINES_MAX + 5;
    const full = demoOf('full', [1, 2]);
    full.streaks[0].curation = 'Maybe';
    const shorts = Array.from({ length: n }, (_, i) => cut(`s${String(i).padStart(2, '0')}`, [1]));
    shorts.forEach((d) => { d.streaks[0].curation = 'Keep'; });
    const t = setup([full, ...shorts]);
    await t.copies.settleAdded(shorts);
    expect(t.names()).toEqual(['full.dem']);
    expect(t.logs.filter((l) => l.includes('not added:'))).toHaveLength(LEFT_OUT_LINES_MAX);
    expect(t.logs.filter((l) => l.includes('kept its own Review mark'))).toHaveLength(n);
    expect(t.toasts[0]).toMatch(new RegExp(`^${n} demos weren't added.* and ${n - 3} more`));
  });
});

describe('opening a project (offerOnOpen)', () => {
  const project = () => [demoOf('full', [1, 2]), cut('short', [1]), demoOf('other', [8])];

  it('lists the copies, and a yes removes them', async () => {
    const t = setup(project());
    t.demos[1].streaks[0].notes = 'nice';
    const [full] = t.demos;
    await t.copies.offerOnOpen();
    const [message, options] = t.ask.mock.calls[0];
    expect(message).toMatch(/^1 demo is a copy of another/);
    expect(options.details).toEqual([expect.objectContaining({ primary: 'short.dem', secondary: expect.stringContaining('Its 1 highlight is in full.dem') })]);
    expect(t.names()).toEqual(['full.dem', 'other.dem']);
    expect(full.streaks[0].notes).toBe('nice');
    expect(t.copies.getKept()).toBeUndefined();
    expect(t.progress.end).toHaveBeenCalledWith('job');
  });

  it('a no removes nothing, is saved on its own, and is not asked again after a reload', async () => {
    const t = setup(project(), { answer: false });
    const before = structuredClone(t.demos);
    await t.copies.offerOnOpen();
    expect(t.demos).toEqual(before);
    expect(t.save).toHaveBeenCalledTimes(1);
    const saved = JSON.parse(JSON.stringify(t.copies.getKept()));
    expect(saved).toEqual(['key-short']);

    const again = setup(project());
    again.copies.setKept(saved);
    await again.copies.offerOnOpen();
    expect(again.ask).not.toHaveBeenCalled();
    // A scan doesn't replace it either.
    const better = demoOf('better', [1, 2, 3], { playback_frames: 500000 });
    again.demos.push(better);
    await again.copies.settleAdded([better]);
    expect(again.names()).toEqual(['short.dem', 'other.dem', 'better.dem']);
  });

  it('asks only about new copies after a no', async () => {
    const t = setup([...project(), cut('short2', [2])]);
    t.copies.setKept(['key-short']);
    await t.copies.offerOnOpen();
    expect(t.ask.mock.calls[0][1].details.map((d) => d.primary)).toEqual(['short2.dem']);
    expect(t.names()).toEqual(['full.dem', 'short.dem', 'other.dem']);
  });

  it('asks nothing when there are no copies, or while a batch may still name their highlights', async () => {
    const alone = setup([demoOf('a', [1]), demoOf('b', [2])]);
    await alone.copies.offerOnOpen();
    expect(alone.ask).not.toHaveBeenCalled();
    expect(alone.progress.begin).not.toHaveBeenCalled();
    const held = setup(project());
    held.held = true;
    await held.copies.offerOnOpen();
    expect(held.ask).not.toHaveBeenCalled();
    expect(held.logs).toHaveLength(1);
  });

  it('checks again after the yes: a batch started, or the staying file gone, removes nothing', async () => {
    for (const change of [(t) => { t.held = true; }, (t) => { t.missing.add(t.demos[0].path); }]) {
      const t = setup(project());
      t.ask.mockImplementation(async () => { change(t); return true; });
      await t.copies.offerOnOpen();
      expect(t.names()).toEqual(['full.dem', 'short.dem', 'other.dem']);
      expect(t.toasts[0]).toMatch(/^Nothing was removed/);
    }
  });

  it('removes only demos that were listed', async () => {
    const t = setup(project());
    t.ask.mockImplementation(async () => { t.demos = [...t.demos, cut('late', [2])]; return true; });
    await t.copies.offerOnOpen();
    expect(t.names()).toEqual(['full.dem', 'other.dem', 'late.dem']);
  });

  it('says when a copy\'s file is missing and which later maps nothing else has', async () => {
    const original = demoOf('m', [1], { signon_maps: ['dod_anzio', 'dod_flash'] });
    const t = setup([original, demoOf('m_split1_anzio', [1])], { missing: [original.path] });
    await t.copies.offerOnOpen();
    expect(t.ask.mock.calls[0][1].details[0].secondary).toMatch(/its file is missing · it also recorded dod_flash/);
  });

  it('a saved answer that is not a list reads as none', () => {
    const t = setup(project());
    t.copies.setKept({ a: 1 });
    expect(t.copies.getKept()).toBeUndefined();
    t.copies.setKept(['key-short', 4, 'key-not-queued']);
    expect(t.copies.getKept()).toEqual(['key-short']);
  });
});

describe('with the review library', () => {
  it('a mark saved for the demo left out ends up on the staying copy, in the library too', async () => {
    const [full, short] = [demoOf('full', [1, 2]), cut('short', [1])];
    [full, short].forEach((d) => d.streaks.forEach((s) => { s.source_key = d.file_key; }));
    const saved = {};
    const bridge = {
      get: async (keys) => Object.fromEntries(keys.filter((k) => saved[k]).map((k) => [k, saved[k]])),
      update: async (key, name, changes) => {
        const d = (saved[key] ||= { name, highlights: {} });
        Object.assign(d.highlights, changes);
      },
    };
    let t;
    const library = createReviewLibrary({
      getDemos: () => t.demos, hasProjectFile: () => false, onBroughtIn: () => {}, bridge, saveDelayMs: 0, log: () => {}, ask: vi.fn(),
    });
    t = setup([short], { lookedUp: library.lookedUp });
    library.sync();
    short.streaks[0].curation = 'Keep';
    library.sync();
    await library.flush();
    const shortEntry = structuredClone(saved['key-short']);

    // Another session: the full demo is there and the short one is added again.
    const again = structuredClone(short);
    delete again.streaks[0].curation;
    t.demos = [full];
    library.noteLoaded();
    t.demos = [full, again];
    library.sync();
    await t.copies.settleAdded([again]);
    library.sync();
    await library.flush();
    expect(t.names()).toEqual(['full.dem']);
    expect(full.streaks[0].curation).toBe('Keep');
    expect(Object.values(saved['key-full'].highlights)).toEqual([expect.objectContaining({ curation: 'Keep' })]);
    // The copy's own entry stays, so a project that still has it loses nothing.
    expect(saved['key-short']).toEqual(shortEntry);
  });
});
