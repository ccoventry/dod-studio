import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ filesExist: vi.fn(), demosNotAsScanned: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./themed_confirm_turn.js', () => ({ confirmInTurn: vi.fn() }));
vi.mock('./queue_progress.js', () => ({ queueProgress: () => null }));
vi.mock('./same_highlight.js', async (original) => {
  const real = await original();
  return { ...real, heldByCopies: vi.fn(real.heldByCopies) };
});

import { LEFT_OUT_LINES_MAX, createQueueCoveredDemos } from './queue_covered_demos.js';
import { createQueueSameHighlights } from './queue_same_highlights.js';
import { createReviewLibrary, libraryEntry, workSignature } from './review_library.js';
import { heldByCopies } from './same_highlight.js';
import { recordTake, resolveTake, streakUid } from './take_index.js';
import { showToast } from './toast.js';
import { demoOf, highlightOf } from './test_fixtures/recording_copies.js';
import { DEMO_JOB, beginDemoJob } from './queue_demo_jobs.js';

const cut = (name, ks, extra = {}) => demoOf(name, ks, { playback_frames: 900, ...extra });

function setup(demos, { missing = [], changed = [], answer = true, checked = [], ...over } = {}) {
  const t = { demos, takeIndex: {}, checked, missing: new Set(missing), changed: new Set(changed), held: false, logs: [], toasts: [], dirty: 0 };
  t.ask = vi.fn(async () => answer);
  t.replaceInGroup = vi.fn();
  t.onMoved = vi.fn();
  t.redrawn = [];
  t.regroup = vi.fn();
  t.save = vi.fn(async (change) => change());
  t.progress = { begin: vi.fn(() => 'job'), end: vi.fn() };
  t.copies = createQueueCoveredDemos({
    getDemos: () => t.demos,
    // queue_state.js's replace keeps the ticks of the demos still queued.
    replaceDemos: (next) => {
      t.demos = next;
      t.checked = t.checked.filter((path) => next.some((d) => d.path === path));
      t.dirty += 1;
    },
    getTakeIndex: () => t.takeIndex,
    isHeld: () => t.held,
    replaceInGroup: t.replaceInGroup,
    checkedRows: { get: () => t.checked, set: (paths) => { t.checked = paths; } },
    onMoved: t.onMoved,
    redrawDemos: (demos) => t.redrawn.push(demos.map((d) => [d.name, (d.setAside || []).length])),
    regroupMatches: t.regroup,
    markDirty: () => { t.dirty += 1; },
    saveIfOnlyChange: t.save,
    disk: {
      exist: vi.fn(async (paths) => paths.map((p) => !t.missing.has(p))),
      notAsScanned: vi.fn(async (entries) => entries.map((e) => e.path).filter((p) => t.changed.has(p))),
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
  it('leaves both in of two that start the same and end differently, and names them (#1972)', async () => {
    const twin = (name, tail) => demoOf(name, [1, 2], { file_key: 'key-m4', file_tail: tail });
    const [bad, whole] = [twin('m4 bad', 'e2'), twin('m4', 'e1')];
    const t = setup([bad, whole]);
    await t.copies.settleAdded([bad, whole]);
    expect(t.names()).toEqual(['m4 bad.dem', 'm4.dem']);
    expect(t.toasts).toHaveLength(1);
    expect(t.toasts[0]).toMatch(/^m4\.dem and m4 bad\.dem start the same but end differently/);

    const inside = [{ ...whole, file_full: 'w' }, { ...bad, file_tail: 'e1', file_full: 'b' }];
    const middle = setup(inside);
    await middle.copies.settleAdded([inside[0]]);
    expect(middle.names()).toEqual(['m4.dem', 'm4 bad.dem']);
    expect(middle.toasts[0]).toMatch(/^m4\.dem and m4 bad\.dem start and end the same but differ in between/);

    const known = setup([whole, bad]);
    await known.copies.settleAdded([bad]);
    expect(known.names()).toEqual(['m4.dem', 'm4 bad.dem']);
    expect(known.toasts[0]).toMatch(/^m4 bad\.dem and m4\.dem/);

    const unrelated = setup([whole, bad, demoOf('other', [8])]);
    await unrelated.copies.settleAdded([unrelated.demos[2]]);
    expect(unrelated.toasts).toEqual([]);
  });

  describe('which copy gets the work set aside with a damaged demo (#1972)', () => {
    const aside = () => [highlightOf(2, { notes: 'n', curation: 'Keep' })];
    const damaged = (extra = {}) => demoOf('m3', [1], { damage: { bytes_unread: 400 }, setAside: aside(), ...extra });
    const whole = () => demoOf('whole', [1, 2]);
    const got = (demo) => demo.streaks[1].notes;

    it.each([[false], [true]])('the one that stays, not a trim left out beside it (whole first: %s)', async (wholeFirst) => {
      const [row, w, trim] = [damaged(), whole(), cut('trim', [1, 2])];
      const t = setup([row, ...(wholeFirst ? [w, trim] : [trim, w])]);
      await t.copies.settleAdded([w, trim]);
      expect(t.names()).toEqual(['whole.dem']);
      expect(got(w)).toBe('n');
    });

    it.each([[false], [true]])('the whole one, not another damaged one (whole first: %s)', async (wholeFirst) => {
      const [row, w, hurt] = [damaged(), whole(), demoOf('hurt', [1, 2], { damage: { bytes_unread: 70 << 20 } })];
      const t = setup([row, ...(wholeFirst ? [w, hurt] : [hurt, w])]);
      await t.copies.settleAdded([w, hurt]);
      expect(got(w)).toBe('n');
      expect(got(hurt)).toBeUndefined();
      expect(t.names()).not.toContain('m3.dem');
    });

    it.each([[[0, 1, 2]], [[2, 1, 0]]])('the whole one already in the project, when the one added is left out as its copy (order %o)', async (order) => {
      const [w, row, again] = [whole(), damaged(), cut('again', [1, 2])];
      const t = setup(order.map((i) => [w, row, again][i]));
      await t.copies.settleAdded([again]);
      // The row itself stays: what is already in the project isn't settled by a scan.
      expect(t.names().sort()).toEqual(['m3.dem', 'whole.dem']);
      expect(got(w)).toBe('n');
      expect(row.setAside).toBeUndefined();
    });

    it('a damaged copy that has it, when the undamaged one has none of it', async () => {
      const [row, w, hurt] = [damaged(), demoOf('whole', [1]), demoOf('hurt', [1, 2], { damage: { bytes_unread: 400 } })];
      const t = setup([row, w, hurt]);
      await t.copies.settleAdded([w, hurt]);
      expect(got(hurt)).toBe('n');
      expect(t.names()).not.toContain('m3.dem');
    });

    it('of two that have all of it, the one the row\'s own work goes to', async () => {
      const row = damaged();
      Object.assign(row.streaks[0], { notes: 'own' });
      const both = [demoOf('b', [1, 2, 7]), demoOf('a', [1, 2, 8])];
      const t = setup([row, ...both]);
      await t.copies.settleAdded(both);
      const [withOwn] = both.filter((d) => d.streaks[0].notes === 'own');
      expect(got(withOwn)).toBe('n');
      expect(t.names()).toHaveLength(2);
    });

    it('the row stays with what only a damaged copy has', async () => {
      const row = damaged({ setAside: [...aside(), highlightOf(3, { notes: 'three' })] });
      const [w, hurt] = [whole(), demoOf('hurt', [1, 2, 3], { damage: { bytes_unread: 70 << 20 } })];
      const t = setup([row, w, hurt]);
      await t.copies.settleAdded([w, hurt]);
      expect(got(w)).toBe('n');
      expect(t.names()).toContain('m3.dem');
      expect(row.setAside.map((s) => s.notes)).toEqual(['three']);
    });

    it('the one with the most of it; the row keeps the rest and stays', async () => {
      const row = damaged({ setAside: [...aside(), highlightOf(3, { notes: 'three' }), highlightOf(9, { notes: 'nine' })] });
      const [some, most] = [demoOf('some', [1, 2, 7]), demoOf('most', [1, 2, 3])];
      const t = setup([row, some, most]);
      await t.copies.settleAdded([some, most]);
      expect(most.streaks.map((s) => s.notes)).toEqual([undefined, 'n', 'three']);
      expect(got(some)).toBeUndefined();
      expect(row.setAside.map((s) => s.notes)).toEqual(['nine']);
      expect(t.names()).toContain('m3.dem');
    });

    it('none while no copy that stays is still the file that was scanned: the row keeps it', async () => {
      const [row, w] = [damaged(), whole()];
      const t = setup([row, w], { changed: [w.path] });
      await t.copies.settleAdded([w]);
      expect(t.names()).toEqual(['m3.dem', 'whole.dem']);
      expect(row.setAside).toHaveLength(1);
    });

    it('none for a row scanned again during the look at the files', async () => {
      const [row, w] = [damaged(), whole()];
      const again = demoOf('m3', [1, 2]);
      const t = setup([row, w], {
        disk: { exist: async (paths) => { t.demos = [again, w]; return paths.map(() => true); }, notAsScanned: async () => [] },
      });
      await t.copies.settleAdded([w]);
      expect(got(w)).toBeUndefined();
    });

    it('over marks only just brought in from the saved ones, which the log names', async () => {
      const [row, w] = [damaged(), whole()];
      Object.assign(w.streaks[1], { curation: 'Skip' });
      const t = setup([row, w], { isBroughtIn: (streak) => streak === w.streaks[1] });
      await t.copies.settleAdded([w]);
      expect(w.streaks[1]).toMatchObject({ curation: 'Keep', notes: 'n' });
      expect(t.logs.join('\n')).toMatch(/saved earlier for whole\.dem\. Saved was: Review: Skip/);
    });

    describe('beside marks brought in from the saved ones', () => {
      /** `demo` with `saved` brought in on highlight 2, compared as the review library does. */
      const broughtIn = (demo, saved) => {
        Object.assign(demo.streaks[1], saved);
        const as = workSignature(demo.streaks[1]);
        return (streak) => streak === demo.streaks[1] && workSignature(streak) === as;
      };

      it.each([['its own', (work) => ({ ks: [1, highlightOf(2, work)] })], ['set aside', (work) => ({ ks: [1], extra: { setAside: [highlightOf(2, work)] } })]])(
        'joins the work of a second row to the first\'s, %s, though that is what was saved',
        async (_, first) => {
          const mine = { curation: 'Keep', notes: 'mine' };
          const { ks, extra } = first(mine);
          const one = demoOf('m1', ks, { damage: { bytes_unread: 400 }, ...extra });
          const [two, w] = [damaged({ setAside: [highlightOf(2, { curation: 'Skip', notes: 'other' })] }), whole()];
          const t = setup([one, two, w], { isBroughtIn: broughtIn(w, mine) });
          await t.copies.settleAdded([w]);
          expect(w.streaks[1].curation).toBe('Keep');
          expect(w.streaks[1].notes).toMatch(/mine[^]*other/);
        },
      );

      const [newer, older] = [{ curation: 'Keep', notes: 'new' }, { curation: 'Skip', notes: 'old' }];
      it.each([['older', older], ['newer', newer]])('joins two pieces of one row for one highlight, with the %s one saved', async (_, saved) => {
        const row = damaged({ setAside: [highlightOf(2, newer), highlightOf(2, older)] });
        const w = whole();
        const t = setup([row, w], { isBroughtIn: broughtIn(w, saved) });
        await t.copies.settleAdded([w]);
        expect(w.streaks[1].curation).toBe('Keep');
        expect(w.streaks[1].notes).toMatch(/new[^]*old/);
      });

      it("puts the project's own mark on the copy that stays, though another new copy with a saved one ranks before it", async () => {
        const mine = demoOf('mine', [1, highlightOf(2, { curation: 'Keep' })], { playback_frames: 800 });
        const [best, between] = [whole(), demoOf('between', [1, 2], { playback_frames: 900 })];
        const t = setup([mine, best, between], { isBroughtIn: broughtIn(between, { curation: 'Skip' }) });
        const { leftOut, replaced } = await t.copies.settleAdded([best, between]);
        expect(t.names()).toEqual(['whole.dem']);
        expect([leftOut[0].demo, replaced[0].demo]).toEqual([between, mine]);
        expect(best.streaks[1].curation).toBe('Keep');
      });

      it('puts a set-aside mark on the copy that stays over one a leaving new copy had saved', async () => {
        const [row, best, between] = [damaged({ playback_frames: 800, setAside: [highlightOf(2, { curation: 'Keep' })] }), whole(), demoOf('between', [1, 2], { playback_frames: 900 })];
        const t = setup([row, best, between], { isBroughtIn: broughtIn(between, { curation: 'Skip' }) });
        await t.copies.settleAdded([best, between]);
        expect(t.names()).toEqual(['whole.dem']);
        expect(best.streaks[1].curation).toBe('Keep');
        expect(t.logs.join('\n')).toMatch(/Review: Skip/);
      });

      it("keeps a mark that isn't only saved over the set-aside one, though a leaving new copy moved something there too", async () => {
        const row = damaged({ playback_frames: 800, setAside: [highlightOf(2, { curation: 'Keep' })] });
        const [best, between] = [demoOf('whole', [1, highlightOf(2, { curation: 'Maybe' })]), demoOf('between', [1, 2], { playback_frames: 900 })];
        const t = setup([row, best, between], { isBroughtIn: broughtIn(between, { notes: 'saved' }) });
        await t.copies.settleAdded([best, between]);
        expect(best.streaks[1].curation).toBe('Maybe');
        // Set by hand on the copy that leaves.
        const [own, whole2, hand] = [damaged({ playback_frames: 800, setAside: [highlightOf(2, { curation: 'Keep' })] }), whole(), demoOf('hand', [1, highlightOf(2, { curation: 'Maybe' })], { playback_frames: 900 })];
        const u = setup([own, whole2, hand]);
        await u.copies.settleAdded([whole2, hand]);
        expect(whole2.streaks[1].curation).toBe('Maybe');
      });

      it('leaves marks an earlier scan brought in to a demo already in the project', async () => {
        const [w, row, again] = [whole(), damaged(), cut('again', [1, 2])];
        const t = setup([w, row, again], { isBroughtIn: broughtIn(w, { curation: 'Skip', notes: 'later' }) });
        await t.copies.settleAdded([again]);
        expect(w.streaks[1].curation).toBe('Skip');
        expect(w.streaks[1].notes).toMatch(/later[^]*n/);
      });

      it('leaves the saved mark where the row\'s own work on the highlight had none', async () => {
        const row = demoOf('m3', [1, highlightOf(2, { notes: 'own' })], { damage: { bytes_unread: 400 }, setAside: aside() });
        const w = whole();
        const t = setup([row, w], { isBroughtIn: broughtIn(w, { curation: 'Skip' }) });
        await t.copies.settleAdded([w]);
        expect(w.streaks[1].curation).toBe('Skip');
        expect(w.streaks[1].notes).toMatch(/own[^]*n/);
      });

      it('and where the first work set aside had none, which the log says of the mark left out', async () => {
        const one = demoOf('m1', [1], { damage: { bytes_unread: 400 }, setAside: [highlightOf(2, { status: 'Captured' })] });
        const [two, w] = [damaged(), whole()];
        const t = setup([one, two, w], { isBroughtIn: broughtIn(w, { curation: 'Skip', notes: 'saved' }) });
        await t.copies.settleAdded([w]);
        expect(w.streaks[1]).toMatchObject({ curation: 'Skip', status: 'Captured' });
        expect(w.streaks[1].notes).toMatch(/saved[^]*n/);
        expect(t.logs.join('\n')).toMatch(/kept its own Review mark over the work set aside earlier.*Review: Keep/);
      });
    });
  });

  it('keeps a covered demo that holds work no scan has matched (#1972)', async () => {
    const [short, full] = [cut('short', [1], { setAside: [highlightOf(9, { notes: 'n' })] }), demoOf('full', [1, 2])];
    const t = setup([short, full]);
    await t.copies.settleAdded([full]);
    expect(t.names()).toEqual(['short.dem', 'full.dem']);
  });

  it('gives work set aside with a damaged demo to the whole copy just added, takes too (#1972)', async () => {
    const [aside, other] = [highlightOf(2, { notes: 'n', status: 'Captured' }), highlightOf(9, { notes: 'elsewhere' })];
    const damaged = demoOf('m3', [], { file_key: 'k', file_tail: 'e2', damage: { bytes_unread: 70 << 20 }, setAside: [aside, other] });
    const whole = demoOf('m3 whole', [1, 2], { file_key: 'k', file_tail: 'e1' });
    const t = setup([damaged, whole]);
    recordTake(t.takeIndex, 'take', [streakUid(damaged.path, aside)]);
    await t.copies.settleAdded([whole]);
    expect(whole.streaks[1]).toMatchObject({ notes: 'n', status: 'Captured' });
    expect(resolveTake(t.takeIndex, 'take')).toEqual([streakUid(whole.path, whole.streaks[1])]);
    expect(damaged.setAside).toEqual([other]);
    expect(t.names()).toEqual(['m3.dem', 'm3 whole.dem']);
    expect(t.toasts).toEqual(["The marks and notes on 1 highlight that the last scan of m3.dem couldn't match are now on m3 whole.dem."]);
    expect(t.logs.join('\n')).toContain('1 highlight found in m3 whole.dem, 1 still set aside with m3.dem');

    const held = setup([{ ...damaged, setAside: [highlightOf(2, { notes: 'n' })] }, demoOf('m3 whole', [1, 2], { file_key: 'k' })]);
    held.held = true;
    await held.copies.settleAdded([held.demos[1]]);
    expect(held.demos[0].setAside).toHaveLength(1);
    expect(held.logs.join('\n')).toContain('keeps it beside');
  });

  it('gives the work to the demo it was made on, added under another name, when another demo took its place (#1972)', async () => {
    for (const marksBroughtIn of [false, true]) {
      const aside = [highlightOf(1, { notes: 'one', curation: 'Keep' }), highlightOf(2, { status: 'Captured', selected: true })];
      aside.forEach((s) => { s.source_key = 'k-old'; });
      const row = demoOf('a', [8], { file_key: 'k-new', setAside: aside });
      const old = demoOf('a_old', [1, 2], { file_key: 'k-old' });
      const other = demoOf('b', [7]);
      if (marksBroughtIn) Object.assign(old.streaks[0], { notes: 'one', curation: 'Keep' });
      const t = setup([row, old, other], { isBroughtIn: (s) => marksBroughtIn && s === old.streaks[0] });
      recordTake(t.takeIndex, 'take', [streakUid(row.path, aside[1])]);
      await t.copies.settleAdded([old, other]);
      expect(old.streaks[0]).toMatchObject({ notes: 'one', curation: 'Keep' });
      expect(old.streaks[1]).toMatchObject({ status: 'Captured', selected: true });
      expect(resolveTake(t.takeIndex, 'take')).toEqual([streakUid(old.path, old.streaks[1])]);
      expect(row.setAside).toBeUndefined();
      expect(t.redrawn).toEqual([[['a.dem', 0], ['a_old.dem', 0]]]); // the row's bookmark goes with the work
      expect(t.names()).toEqual(['a.dem', 'a_old.dem', 'b.dem']);
      expect(t.toasts).toEqual(["The marks and notes on 2 highlights that the last scan of a.dem couldn't match are now on a_old.dem."]);
    }
  });

  it('draws the demos again once all set-aside work has moved, with what repeats another by then (#1972)', async () => {
    const aside = (k) => highlightOf(k, { notes: `n${k}`, curation: 'Keep', status: 'Captured', source_key: 'k' });
    const damaged = (name, ...ks) => demoOf(name, [1], { file_key: 'k', file_tail: name, damage: { bytes_unread: 9 << 20 }, setAside: ks.map(aside) });
    const whole = demoOf('whole', [1, 4, 5, 6, 7], { file_key: 'k', file_tail: 'whole' });
    // Longer, so its highlight 6 is the one kept until the whole one's has work.
    const longer = demoOf('longer', [1, 6, 20], { playback_frames: 200000 });
    const other = demoOf('other', [30]);
    let t;
    const same = createQueueSameHighlights({ getDemos: () => t.demos, log: () => {}, now: () => 0 });
    const drawn = [];
    t = setup([damaged('a', 4, 5), damaged('b', 6, 7), longer, other, whole], {
      markDirty: () => same.logChanges(),
      redrawDemos: (demos) => drawn.push({ names: demos.map((d) => d.name).sort(), isRepeat: !!same.repeatOf(whole.streaks[3]) }),
    });
    expect(same.repeatOf(whole.streaks[3])).toBeTruthy();
    await null;
    await t.copies.settleAdded([whole]);
    expect(whole.streaks.map((s) => s.notes)).toEqual([undefined, 'n4', 'n5', 'n6', 'n7']);
    expect(drawn).toEqual([{ names: ['a.dem', 'b.dem', 'longer.dem', 'whole.dem'], isRepeat: false }]);
  });

  it('gives set-aside work to a copy whose file is there, not to a missing one with more of it (#1972)', async () => {
    const row = demoOf('m3', [], { file_key: 'k', damage: { bytes_unread: 70 << 20 }, setAside: [highlightOf(1, { notes: 'one' }), highlightOf(2, { notes: 'two' })] });
    const [missing, there] = [demoOf('m3 missing', [1, 2]), demoOf('m3 there', [1])];
    [missing, there].forEach((d) => { d.file_key = 'k'; });
    const t = setup([row, missing, there], { missing: [missing.path] });
    await t.copies.settleAdded([there]);
    expect(there.streaks[0].notes).toBe('one');
    expect(missing.streaks.map((s) => s.notes)).toEqual([undefined, undefined]);
    expect(row.setAside.map((s) => s.notes)).toEqual(['two']);
  });

  // #2059: a copy that stopped at its full size, with nothing listed before
  // the cut or with a gap ahead of it, which Repair could cut out.
  it('leaves out a copy cut off before its end beside the whole demo, whatever its scan read', async () => {
    const cutOff = (ks) => demoOf('stopped', ks, { file_key: 'k', file_tail: 'zeros', damage: { bytes_unread: 70 << 20 }, lost_directory: true });
    const whole = () => demoOf('m3', [1, 2], { file_key: 'k', file_tail: 'end' });
    for (const ks of [[], [1]]) {
      for (const [order, wholeAdded] of [[0, true], [1, true], [0, false]]) {
        const [stopped, full] = [cutOff(ks), whole()];
        const t = setup(order ? [full, stopped] : [stopped, full]);
        const { leftOut } = await t.copies.settleAdded(wholeAdded ? [stopped, full] : [stopped]);
        expect(t.names()).toEqual(['m3.dem']);
        expect(leftOut.map((p) => p.demo)).toEqual([stopped]);
        expect(t.toasts).toEqual(["stopped.dem wasn't added: it is a copy of m3.dem that was cut off before its end."]);
        expect(t.logs.join('\n')).toContain('stopped.dem (of m3.dem)');
      }
    }
  });

  describe('a cut-off copy with a gap, just added beside the whole demo', () => {
    const cutOff = (ks, extra = {}) => demoOf('stopped', ks, { file_key: 'k', damage: { bytes_unread: 70 << 20 }, lost_directory: true, ...extra });
    const whole = (extra = {}) => demoOf('m3', [1, 2], { file_key: 'k', ...extra });
    const settle = async (demos, added, over) => {
      const t = setup(demos, over);
      await t.copies.settleAdded(added);
      return t;
    };

    it('hands its marks, brought in or not, and its take to the whole one', async () => {
      for (const isSaved of [true, false]) {
        const [stopped, full] = [cutOff([1]), whole()];
        Object.assign(stopped.streaks[0], { curation: 'Keep', notes: 'one' });
        const t = setup([full, stopped], { isBroughtIn: (s) => isSaved && s === stopped.streaks[0] });
        recordTake(t.takeIndex, 'take', [streakUid(stopped.path, stopped.streaks[0])]);
        await t.copies.settleAdded([stopped]);
        expect(t.names()).toEqual(['m3.dem']);
        expect(full.streaks[0]).toMatchObject({ curation: 'Keep', notes: 'one' });
        expect(resolveTake(t.takeIndex, 'take')).toEqual([streakUid(full.path, full.streaks[0])]);
        expect(t.toasts).toEqual(["stopped.dem wasn't added: it is a copy of m3.dem that was cut off before its end. Your work moved over."]);
      }
    });

    it('logs what the whole one had of its own already', async () => {
      const [stopped, full] = [cutOff([1]), whole()];
      stopped.streaks[0].curation = 'Maybe';
      full.streaks[0].curation = 'Keep';
      const t = await settle([full, stopped], [stopped]);
      expect(full.streaks[0].curation).toBe('Keep');
      expect(t.logs.join('\n')).toMatch(/m3\.dem kept its own Review mark\. The copy that left had: .*Maybe/);
    });

    it('stays when a highlight of it is in no demo that stays', async () => {
      const [stopped, other] = [cutOff([1, 2]), whole({ streaks: [highlightOf(2), highlightOf(3)] })];
      expect((await settle([stopped, other], [stopped, other])).names()).toEqual(['stopped.dem', 'm3.dem']);
    });

    it('goes too when the whole one leaves for a re-saved copy', async () => {
      for (const ks of [[], [1]]) {
        const [resaved, full, stopped] = [demoOf('m3 resaved', [1, 2], { playback_frames: 200000 }), whole(), cutOff(ks)];
        const t = await settle([resaved, full, stopped], [full, stopped]);
        expect(t.names()).toEqual(['m3 resaved.dem']);
        expect(t.toasts).toContain("stopped.dem wasn't added: it is a copy of m3 resaved.dem that was cut off before its end.");
      }
    });

    it('leaves once, by the usual rule, when nothing after a gap was lost', async () => {
      const [stopped, full] = [cutOff([1], { damage: { bytes_unread: 400 } }), whole()];
      const t = await settle([full, stopped], [stopped]);
      expect(t.names()).toEqual(['m3.dem']);
      expect(t.toasts).toEqual(["stopped.dem wasn't added: all its highlights are in m3.dem."]);
    });

    it('stays when it was in the project, is being repaired, or its file or the whole one\'s is gone or another now', async () => {
      const stays = async (over, wholeExtra = {}, added = (stopped) => [stopped]) => {
        const [stopped, full] = [cutOff([]), whole(wholeExtra)];
        const t = await settle([stopped, full], added(stopped, full), over);
        return t.demos.includes(stopped);
      };
      expect(await stays({})).toBe(false);
      expect(await stays({}, {}, (_, full) => [full])).toBe(true);
      expect(await stays({}, { file_key: 'k2' })).toBe(true);
      expect(await stays({}, { damage: { bytes_unread: 70 << 20 } })).toBe(true);
      for (const file of [cutOff([]).path, whole().path]) {
        expect(await stays({ missing: [file] })).toBe(true);
        expect(await stays({ changed: [file] })).toBe(true);
      }
      const [stopped, full] = [cutOff([]), whole()];
      const end = beginDemoJob(stopped.path, DEMO_JOB.REPAIR);
      expect((await settle([stopped, full], [stopped])).demos).toContain(stopped);
      end();
    });

    it('stays when a batch or a review took it up while the saved marks were asked about', async () => {
      const [stopped, full] = [cutOff([]), whole()];
      const t = setup([stopped, full], { lookedUp: async () => ({ answered: Promise.resolve() }) });
      t.held = true;
      await t.copies.settleAdded([stopped]);
      await new Promise((done) => { setTimeout(done, 0); });
      expect(t.demos).toContain(stopped);
    });
  });

  it('gives the work of two demos that were at a row\'s path in turn to each its own, and none to the other (#1972)', async () => {
    const one = (k, extra) => {
      const s = highlightOf(k, extra);
      ['kills', 'victims', 'viewdemo_times'].forEach((key) => { s[key] = s[key].slice(0, 1); });
      return Object.assign(s, { end_index: 0, kill_count: 1 });
    };
    // B's kill fits A's highlight: the same player, weapon and victim, at another time.
    const ofB = one(5, { notes: 'of B', status: 'Captured', source_key: 'k-b' });
    ofB.victims = one(2, {}).victims;
    const build = (demos) => setup([demoOf('a', [8], { file_key: 'k-c', setAside: [one(2, { notes: 'of A', source_key: 'k-a' }), { ...ofB }] }), ...demos]);
    const a = demoOf('a_old', [one(2, {})], { file_key: 'k-a' });
    const t = build([a]);
    await t.copies.settleAdded([a]);
    expect(a.streaks[0].notes).toBe('of A');
    expect(a.streaks[0].status).toBe('None');
    expect(t.demos[0].setAside.map((s) => s.notes)).toEqual(['of B']);

    const [a2, b2] = [demoOf('a_old', [one(2, {})], { file_key: 'k-a' }), demoOf('b_old', [{ ...ofB, notes: undefined, status: 'None' }], { file_key: 'k-b' })];
    const both = build([a2, b2]);
    await both.copies.settleAdded([a2, b2]);
    expect(a2.streaks[0].notes).toBe('of A');
    expect(b2.streaks[0]).toMatchObject({ notes: 'of B', status: 'Captured' });
    expect(both.demos[0].setAside).toBeUndefined();
  });

  it('a damaged demo leaves with its own work first, as newer, then the work set aside; also when it was cut short (#1972)', async () => {
    const aside = () => highlightOf(2, { notes: 'old', curation: 'Keep' });
    const short = highlightOf(2, { notes: 'new', curation: 'Maybe' });
    ['kills', 'victims', 'viewdemo_times'].forEach((key) => { short[key] = short[key].slice(0, 2); });
    short.end_index = 1;
    for (const file_key of ['k', 'k-short']) {
      const damaged = demoOf('m3', [1, { ...short }], { file_key, file_tail: 'e2', damage: { bytes_unread: 400 }, setAside: [aside()] });
      const whole = demoOf('m3 whole', [1, 2], { file_key: 'k', file_tail: 'e1' });
      const t = setup([damaged, whole]);
      await t.copies.settleAdded([whole]);
      expect(t.names()).toEqual(['m3 whole.dem']);
      expect(whole.streaks[1].curation).toBe('Maybe');
      expect(whole.streaks[1].notes).toMatch(/new[^]*old/);
      expect(t.toasts.join('\n')).toContain('part of the work set aside earlier was left out');
    }
  });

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
    expect(t.toasts[0]).toMatch(/full\.dem replaced short\.dem.*Your work moved over/);
  });

  it('does not replace a demo in the project while its split runs, and the log says why (#2137)', async () => {
    const [short, full] = [cut('short', [1]), demoOf('full', [1, 2])];
    const t = setup([short, full]);
    const endSplit = beginDemoJob(short.path, DEMO_JOB.SPLIT);
    try {
      const { replaced } = await t.copies.settleAdded([full]);
      expect(replaced).toEqual([]);
      expect(t.names()).toEqual(['short.dem', 'full.dem']);
      expect(t.logs[0]).toBe('[copies] staying while a Split or Repair of them runs, whatever copy holds their highlights: C:\\demos\\short.dem');
    } finally {
      endSplit();
    }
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
    const there = async (paths) => paths.map(() => true);
    for (const disk of [{ exist: async () => null, notAsScanned: async () => [] }, { exist: there, notAsScanned: async () => null }]) {
      const [full, short] = [demoOf('full', [1, 2]), cut('short', [1])];
      const t = setup([full, short], { disk });
      await t.copies.settleAdded([short]);
      expect(t.names()).toEqual(['full.dem', 'short.dem']);
      expect(t.logs).toEqual([expect.stringContaining('could not check')]);
    }
  });

  it('works out what leaves from the queue as it is after the look at the disk', async () => {
    const [full, short] = [demoOf('full', [1, 2]), cut('short', [1])];
    const t = setup([full, short], {
      // The full demo is removed by hand meanwhile.
      disk: { exist: async (paths) => { t.demos = [short]; return paths.map(() => true); }, notAsScanned: async () => [] },
    });
    await t.copies.settleAdded([short]);
    expect(t.names()).toEqual(['short.dem']);
  });

  it('leaves alone a demo pointed at another file during the look', async () => {
    const [full, short] = [demoOf('full', [1, 2]), cut('short', [1])];
    const t = setup([full, short], {
      disk: { exist: async (paths) => { full.path = 'D:\\elsewhere\\full.dem'; return paths.map(() => true); }, notAsScanned: async () => [] },
    });
    await t.copies.settleAdded([short]);
    expect(t.names()).toEqual(['full.dem', 'short.dem']);
  });

  it('a multi-map original stays while a later map has no piece in the project whose file is there', async () => {
    const maps = { signon_maps: ['dod_anzio', 'dod_flash'], playback_frames: 200000 };
    const make = () => [demoOf('m', [1, 2], maps), demoOf('m_split1_anzio', [1, 2]), demoOf('m_split2_flash', [7], { map_name: 'dod_flash', signon_maps: ['dod_flash'] })];
    const settle = async (pick, over) => {
      const demos = make();
      const t = setup(pick(demos), over);
      await t.copies.settleAdded([t.demos.at(-1)]);
      return t.names();
    };
    // Its first piece added beside it, then it beside its first piece.
    expect(await settle(([o, p1]) => [o, p1])).toEqual(['m.dem', 'm_split1_anzio.dem']);
    expect(await settle(([o, p1]) => [p1, o])).toEqual(['m_split1_anzio.dem', 'm.dem']);
    const all = ([o, p1, p2]) => [o, p2, p1];
    expect(await settle(all)).toEqual(['m_split2_flash.dem', 'm_split1_anzio.dem']);
    const p2Path = make()[2].path;
    expect(await settle(all, { missing: [p2Path] })).toHaveLength(3);
    expect(await settle(all, { changed: [p2Path] })).toHaveLength(3);
    const open = setup(make().slice(0, 2));
    await open.copies.offerOnOpen();
    expect(open.ask).not.toHaveBeenCalled();
  });

  // A later map's piece shares no highlight with its original, so only
  // piecesOf puts it into the look on disk: a later repair's pieces must be
  // found there too, or m.dem stays (#2425, the PC's covered-demos check).
  it("a multi-map original leaves beside its later repair's pieces of every map", async () => {
    const maps = { signon_maps: ['dod_anzio', 'dod_flash'], playback_frames: 200000 };
    const t = setup([
      demoOf('m', [1, 2], maps),
      demoOf('m_repaired-2_split2_flash', [7], { map_name: 'dod_flash', signon_maps: ['dod_flash'] }),
      demoOf('m_repaired-2_split1_anzio', [1, 2]),
    ]);
    await t.copies.settleAdded([t.demos.at(-1)]);
    expect(t.names()).toEqual(['m_repaired-2_split2_flash.dem', 'm_repaired-2_split1_anzio.dem']);
  });

  it('a multi-map original stays, or is added, beside a later piece that is cut off or short: added, added to and on open', async () => {
    const cutEnd = { read_up_to_secs: 900, bytes_unread: 8, reason: 'x' };
    const make = (damage, piece2) => [
      demoOf('m', [1, 2], { signon_maps: ['dod_anzio', 'dod_flash'], playback_frames: 200000, damage }),
      demoOf('m_split1_anzio', [1, 2]),
      demoOf('m_split2_flash', [7], { map_name: 'dod_flash', signon_maps: ['dod_flash'], ...piece2 }),
    ];
    const originalStays = async (...args) => {
      const demos = () => make(...args);
      const added = setup([demos()[1], demos()[2], demos()[0]]);
      await added.copies.settleAdded([added.demos[2]]);
      const addedTo = setup(demos());
      await addedTo.copies.settleAdded(addedTo.demos.slice(1));
      const opened = setup(demos());
      await opened.copies.offerOnOpen();
      return [added, addedTo, opened].map((t) => t.names().includes('m.dem'));
    };
    const [stays, leaves] = [[true, true, true], [false, false, false]];
    // Both cut off: the piece may end before the original does.
    expect(await originalStays(cutEnd, { damage: cutEnd })).toEqual(stays);
    // Split from a cut-off copy: undamaged, and short.
    expect(await originalStays(null, { playback_frames: 95000 })).toEqual(stays);
    expect(await originalStays(cutEnd, {})).toEqual(leaves);
    expect(await originalStays(null, {})).toEqual(leaves);
  });

  it('says your work moved only when some did, and says when the copy that stays has its own', async () => {
    const replace = async (work, own) => {
      const [short, full] = [cut('short', [1]), demoOf('full', [1, 2])];
      Object.assign(short.streaks[0], work);
      Object.assign(full.streaks[0], own);
      const t = setup([short, full]);
      await t.copies.settleAdded([full]);
      return { toast: t.toasts[0], log: t.logs.join('\n') };
    };
    const none = await replace({}, {});
    expect(none.toast).toMatch(/all its highlights\.$/);
    expect(none.log).not.toContain('moved the work');
    const skip = await replace({ curation: 'Skip' }, { selected: true });
    expect(skip.toast).toMatch(/Your work on 1 highlight didn't move over/);
    expect(skip.log).not.toContain('moved the work');
    expect(skip.log).toContain('full.dem kept its own tick over the Skip mark. The copy that left had: Review: Skip');
    const part = await replace({ curation: 'Keep', clipName: 'a' }, { curation: 'Maybe' });
    expect(part.toast).toMatch(/Your work moved over, but on 1 highlight part of it didn't/);
    expect(part.log).toContain('moved the work on 1 of them');
    expect((await replace({ curation: 'Keep' }, {})).toast).toMatch(/Your work moved over\.$/);
  });

  describe('two copies marked differently leave for one with no mark (#1590)', () => {
    const settle = async (own = {}) => {
      const [a, b, full] = [cut('a', [1, 2], { playback_frames: 950 }), cut('b', [1, 2]), demoOf('full', [1, 2, 3])];
      Object.assign(a.streaks[0], { curation: 'Keep', selected: true, notes: 'opener', status: 'Captured' });
      Object.assign(b.streaks[0], { curation: 'Skip', notes: 'blurry' });
      [a, b].forEach((d) => { d.streaks[1].curation = 'Maybe'; });
      Object.assign(full.streaks[0], own);
      const t = setup([a, b, full]);
      await t.copies.settleAdded([full]);
      expect(t.names()).toEqual(['full.dem']);
      return { t, full };
    };

    it('it stays unmarked and unticked; the notes, the status and marks that agree move', async () => {
      const { t, full } = await settle();
      expect(full.streaks[0]).toMatchObject({ selected: false, notes: 'opener / blurry', status: 'Captured' });
      expect(full.streaks[0].curation).toBeUndefined();
      expect(full.streaks[1].curation).toBe('Maybe');
      expect(t.toasts[0]).toContain('On 1 highlight the copies were marked differently, so it has no mark now and Review asks about it.');
      expect(t.logs.filter((l) => l.includes('marked differently'))).toEqual([
        expect.stringContaining('no mark put on full.dem, nor the tick of a marked copy, as the copies were marked differently: Keep in a.dem, Skip in b.dem'),
      ]);
    });

    it('a tick set by hand on a third copy with no mark still moves', async () => {
      const [a, b, c, full] = [cut('a', [1]), cut('b', [1]), cut('c', [1]), demoOf('full', [1, 2])];
      Object.assign(a.streaks[0], { curation: 'Keep' });
      Object.assign(b.streaks[0], { curation: 'Skip' });
      c.streaks[0].selected = true;
      const t = setup([a, b, c, full]);
      await t.copies.settleAdded([full]);
      expect(full.streaks[0].selected).toBe(true);
      expect(full.streaks[0].curation).toBeUndefined();
    });

    it('its own mark stands, as before', async () => {
      const { t, full } = await settle({ curation: 'Skip' });
      expect(full.streaks[0].curation).toBe('Skip');
      expect(t.toasts[0]).not.toContain('marked differently');
    });
  });

  it('a captured or rendered status replaces one set by hand, and the message and log say so', async () => {
    const replace = async (work, own) => {
      const [short, full] = [cut('short', [1]), demoOf('full', [1, 2])];
      Object.assign(short.streaks[0], work);
      Object.assign(full.streaks[0], own);
      const t = setup([short, full]);
      await t.copies.settleAdded([full]);
      return { toast: t.toasts[0], log: t.logs.join('\n') };
    };
    const pending = { status: 'Pending', statusByHand: true };
    const taken = await replace({ status: 'Captured', start_index: 1 }, pending);
    expect(taken.toast).toMatch(/Your work moved over\. On 1 highlight the status is now the one from the copy that left, which was captured or rendered\.$/);
    expect(taken.log).toContain('the status in full.dem was Pending, set by hand, and is now Captured, as in the copy that left, with the Kill Range of its clip: kills 2-3 instead of every kill');
    const ownRange = await replace({ status: 'Rendered' }, { status: 'Captured', end_index: 0 });
    expect(ownRange.toast).toMatch(/on 1 highlight part of it didn't.*On 1 highlight the status is now/);
    expect(ownRange.log).toMatch(/was Captured, and is now Rendered, as in the copy that left$/m);
    expect(ownRange.log).toContain('full.dem kept its own Kill Range');
    expect(ownRange.log).toContain('the clip from the copy that left has kills 1-3, not the Kill Range full.dem kept');
  });

  it('a captured cut whose status stays behind still names its clip\'s kills in the log', async () => {
    const clipLine = (kills) => `the clip from the copy that left has ${kills}, not the Kill Range full.dem kept`;
    const replace = async (cuts, own) => {
      const full = demoOf('full', [1, 2]);
      Object.assign(full.streaks[0], own);
      const shorts = cuts.map((work, i) => {
        const short = cut(`short${i}`, [1], { playback_frames: 900 - i });
        Object.assign(short.streaks[0], work);
        return short;
      });
      const t = setup([...shorts, full]);
      await t.copies.settleAdded([full]);
      expect(t.names()).toEqual(['full.dem']);
      return { log: t.logs.join('\n'), range: [full.streaks[0].start_index, full.streaks[0].end_index] };
    };
    // Already captured with every kill: the cut's clip has two of them.
    const captured = await replace([{ status: 'Captured', start_index: 1 }], { status: 'Captured' });
    expect(captured.range).toEqual([0, 2]);
    expect(captured.log).toContain(clipLine('kills 2-3'));
    // The cut's clip has every kill, so no Kill Range of its own stayed behind.
    expect((await replace([{ status: 'Captured' }], { status: 'Captured', start_index: 1 })).log).toContain(clipLine('kills 1-3'));
    // Two captured cuts: the first one's range moved, the other's clip differs.
    const two = await replace([{ status: 'Captured', start_index: 1 }, { status: 'Captured' }], {});
    expect(two.log.match(/the clip from the copy that left has/g)).toHaveLength(1);
    // The same kills: nothing to say.
    expect((await replace([{ status: 'Captured' }], { status: 'Captured' })).log).not.toContain('the clip from');
  });

  describe('when the project ends up as it was', () => {
    const settle = async ({ work = {}, take = false, project = [demoOf('full', [1, 2])], added = [cut('short', [1])], ...over } = {}) => {
      Object.assign(added[0].streaks[0], work);
      const t = setup([...project, ...added], over);
      if (take) recordTake(t.takeIndex, 'session/take', [streakUid(added[0].path, added[0].streaks[0])], {});
      const takeBackMarks = vi.fn();
      await t.copies.settleAdded(added, { takeBackMarks });
      return { t, takeBackMarks };
    };

    it('takes back exactly the marks it made itself', async () => {
      const { t, takeBackMarks } = await settle();
      expect(t.names()).toEqual(['full.dem']);
      expect(takeBackMarks.mock.calls).toEqual([[t.dirty]]);
    });

    it('takes back none when work or a take moved, a demo was replaced, or one added demo stays', async () => {
      for (const changed of [
        { work: { curation: 'Keep' } },
        { take: true },
        { project: [cut('tiny', [2])], added: [demoOf('full', [1, 2])] },
        { added: [cut('short', [1]), demoOf('new', [8])] },
      ]) {
        expect((await settle(changed)).takeBackMarks).not.toHaveBeenCalled();
      }
    });

    it('takes them back after a put-off look too', async () => {
      const { t, takeBackMarks } = await settle({ lookedUp: async () => ({ answered: Promise.resolve() }) });
      await vi.waitFor(() => expect(takeBackMarks.mock.calls).toEqual([[1]]));
      expect(t.names()).toEqual(['full.dem']);
    });
  });

  it('leaves a group of halves alone when two demos take a part\'s place', async () => {
    const [half, a, b] = [cut('half', [1, 2], { playback_frames: 900 }), demoOf('a', [1, 3]), demoOf('b', [2, 4])];
    const t = setup([half, a, b]);
    await t.copies.settleAdded([a, b]);
    expect(t.names()).toEqual(['a.dem', 'b.dem']);
    expect(t.replaceInGroup).not.toHaveBeenCalled();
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

  it('after that answer the new demo is a row like any other: it stays while a batch or review runs', async () => {
    const [full, short] = [demoOf('full', [1, 2]), cut('short', [1])];
    let checked;
    const looked = new Promise((resolve) => { checked = resolve; });
    const t = setup([full, short], {
      lookedUp: async () => ({ answered: Promise.resolve() }),
      disk: { exist: async (paths) => { setTimeout(checked, 5); return paths.map(() => true); }, notAsScanned: async () => [] },
    });
    t.held = true;
    await t.copies.settleAdded([short]);
    await looked;
    expect(t.names()).toEqual(['full.dem', 'short.dem']);
  });

  it('logs a failure after that answer', async () => {
    const [full, short] = [demoOf('full', [1, 2]), cut('short', [1])];
    const t = setup([full, short], {
      lookedUp: async () => ({ answered: Promise.resolve() }),
      disk: { exist: async () => { throw new Error('no disk'); }, notAsScanned: async () => [] },
    });
    await t.copies.settleAdded([short]);
    await vi.waitFor(() => expect(t.logs).toEqual([expect.stringMatching(/could not look for copies.*no disk/)]));
  });

  it('names every demo left out in the log, past the first ones on one line, and never drops work kept out', async () => {
    const n = LEFT_OUT_LINES_MAX + 5;
    const full = demoOf('full', [1, 2]);
    full.streaks[0].curation = 'Maybe';
    const shorts = Array.from({ length: n }, (_, i) => cut(`s${String(i).padStart(2, '0')}`, [1]));
    shorts.forEach((d) => { d.streaks[0].curation = 'Keep'; });
    const t = setup([full, ...shorts]);
    await t.copies.settleAdded(shorts);
    expect(t.names()).toEqual(['full.dem']);
    expect(t.logs.filter((l) => l.includes('[copies] not added:'))).toHaveLength(LEFT_OUT_LINES_MAX);
    const [rest, ...more] = t.logs.filter((l) => l.includes('also not added:'));
    expect(more).toEqual([]);
    expect(rest.match(/\(in full\.dem\)/g)).toHaveLength(5);
    shorts.forEach((d) => expect(t.logs.some((l) => l.includes(d.name))).toBe(true));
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
    expect(options.details).toEqual([expect.objectContaining({
      primary: 'short.dem',
      secondary: ['Remove: C:\\demos', 'Keep: full.dem in C:\\demos · its 1 highlight is there'],
      title: 'Remove: C:\\demos\\short.dem\nKeep: C:\\demos\\full.dem',
    })]);
    expect(t.names()).toEqual(['full.dem', 'other.dem']);
    expect(full.streaks[0].notes).toBe('nice');
    expect(t.copies.getKept()).toBeUndefined();
    expect(t.progress.end).toHaveBeenCalledWith('job');
    expect(t.regroup).toHaveBeenCalledTimes(1);
    expect(t.toasts).toEqual(['Removed 1 copy from the project; no file was deleted. Your work moved over.']);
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

  const answerYesAfter = async (change) => {
    const t = setup(project());
    t.ask.mockImplementation(async () => { change(t); return true; });
    await t.copies.offerOnOpen();
    expect(t.names()).toEqual(['full.dem', 'short.dem', 'other.dem']);
    return t;
  };

  it('a yes after the staying file went missing removes nothing, and says the files changed', async () => {
    const t = await answerYesAfter((u) => { u.missing.add(u.demos[0].path); });
    expect(t.toasts).toEqual(['Nothing was removed: the demos or their files changed while the question was open.']);
    expect(t.logs.at(-1)).toContain('no longer covered');
  });

  it('a yes after a batch or a review started removes nothing, and says that', async () => {
    const t = await answerYesAfter((u) => { u.held = true; });
    expect(t.toasts).toEqual(["Nothing was removed: a batch or a review is using these demos. You'll be asked again when the project is next opened."]);
    expect(t.logs.at(-1)).toMatch(/no copy removed: a batch or a review/);
    expect(t.logs.join('\n')).not.toContain('no longer covered');
  });

  it('a yes after a repair of the copy started keeps it in the project (#2137)', async () => {
    let endRepair = () => {};
    try {
      const t = await answerYesAfter((u) => { endRepair = beginDemoJob(u.demos[1].path, DEMO_JOB.REPAIR); });
      expect(t.toasts).toEqual(['Nothing was removed: the demos or their files changed while the question was open.']);
      expect(t.logs.join('\n')).toContain('staying while a Split or Repair of them runs');
    } finally {
      endRepair();
    }
  });

  it('does not list a damaged demo Repair can bring more of back', async () => {
    const t = setup([demoOf('full', [1, 2]), cut('broken', [1], { damage: { bytes_unread: 70 << 20 } })]);
    await t.copies.offerOnOpen();
    expect(t.ask).not.toHaveBeenCalled();
  });

  it('after the yes, a copy whose keeper is gone stays and the others still go', async () => {
    const t = setup([...project(), demoOf('full2', [5, 6]), cut('short2', [5])]);
    t.ask.mockImplementation(async () => { t.missing.add(t.demos[0].path); return true; });
    await t.copies.offerOnOpen();
    expect(t.ask.mock.calls[0][1].details).toHaveLength(2);
    expect(t.names()).toEqual(['full.dem', 'short.dem', 'other.dem', 'full2.dem']);
    expect(t.toasts).toEqual(['Removed 1 copy from the project; no file was deleted.']);
  });

  it('an answer given after another project took the queue changes nothing there', async () => {
    for (const answer of [false, true]) {
      const t = setup(project());
      // The other project has the same files.
      t.ask.mockImplementation(async () => { t.demos = project(); t.copies.setKept(undefined); return answer; });
      await t.copies.offerOnOpen();
      expect(t.copies.getKept()).toBeUndefined();
      expect(t.names()).toEqual(['full.dem', 'short.dem', 'other.dem']);
      expect(t.save).not.toHaveBeenCalled();
      expect(t.dirty).toBe(0);
      expect(t.toasts).toEqual([]);
    }
  });

  it('is asked only while a demo it lists is still there', async () => {
    const t = setup(project());
    await t.copies.offerOnOpen();
    const { stillWanted } = t.ask.mock.calls[0][2];
    t.demos = project();
    expect(stillWanted()).toBe(false);
    const again = setup(project());
    again.ask.mockImplementation(async (_m, _o, turn) => { expect(turn.stillWanted()).toBe(true); return false; });
    await again.copies.offerOnOpen();
    expect(again.ask).toHaveBeenCalledTimes(1);
  });

  it('removes only demos that were listed', async () => {
    const t = setup(project());
    t.ask.mockImplementation(async () => { t.demos = [...t.demos, cut('late', [2])]; return true; });
    await t.copies.offerOnOpen();
    expect(t.names()).toEqual(['full.dem', 'other.dem', 'late.dem']);
  });

  it('says when a copy\'s file is missing', async () => {
    const t = setup(project());
    t.missing.add(t.demos[1].path);
    await t.copies.offerOnOpen();
    expect(t.ask.mock.calls[0][1].details[0].secondary[0]).toBe('Remove: C:\\demos (its file is missing)');
    // Nor is it told to be on disk, once removed.
    expect(t.toasts[0]).not.toMatch(/on disk/);
  });

  it('labels which folder goes and which stays when the copies share a name', async () => {
    const t = setup([demoOf('full', [1, 2]), cut('full', [1, 2], { path: 'D:\\old\\full.dem', file_key: 'k2' })]);
    await t.copies.offerOnOpen();
    expect(t.ask.mock.calls[0][1].details[0].secondary)
      .toEqual(['Remove: D:\\old', 'Keep: C:\\demos (same name) · all 2 highlights are there']);
  });

  it('compares the highlights once for the question and once after the yes', async () => {
    heldByCopies.mockClear();
    await setup(project(), { answer: false }).copies.offerOnOpen();
    expect(heldByCopies).toHaveBeenCalledTimes(1);
    heldByCopies.mockClear();
    await setup(project()).copies.offerOnOpen();
    expect(heldByCopies).toHaveBeenCalledTimes(2);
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
  it('the project\'s mark wins over an older one saved for the demo just added (#1963)', async () => {
    const [cutDemo, full] = [cut('short', [1, 2]), demoOf('full', [1, 2, 3])];
    [cutDemo, full].forEach((d) => d.streaks.forEach((s) => { s.source_key = d.file_key; }));
    const older = demoOf('full', [1, 2]);
    Object.assign(older.streaks[0], { curation: 'Keep', notes: 'old' });
    older.streaks[1].curation = 'Maybe';
    const saved = { 'key-full': { name: 'full.dem', highlights: Object.fromEntries(older.streaks.map((s, i) => [i, libraryEntry(s)])) } };
    const bridge = {
      get: async (keys) => Object.fromEntries(keys.filter((k) => saved[k]).map((k) => [k, saved[k]])),
      update: vi.fn(async () => {}),
    };
    let t;
    const library = createReviewLibrary({
      getDemos: () => t.demos, hasProjectFile: () => true, onBroughtIn: () => {}, bridge, saveDelayMs: 0, log: () => {}, ask: async () => true,
    });
    t = setup([cutDemo], { lookedUp: library.lookedUp, isBroughtIn: library.isBroughtIn });
    cutDemo.streaks[0].curation = 'Skip';
    cutDemo.streaks[1].clipName = 'opener';
    library.noteLoaded();
    t.demos = [cutDemo, full];
    library.sync();
    await t.copies.settleAdded([full]);
    await vi.waitFor(() => expect(t.names()).toEqual(['full.dem']));
    expect(full.streaks[0]).toMatchObject({ curation: 'Skip', selected: false, notes: 'old' });
    // Nothing in the project says otherwise: the saved mark stands.
    expect(full.streaks[1]).toMatchObject({ curation: 'Maybe', clipName: 'opener' });
    expect(t.logs.join('\n')).toMatch(/the project's work replaced the Review mark saved earlier for full\.dem\. Saved was: Review: Keep/);
    library.sync();
    await library.flush();
    expect(Object.values(bridge.update.mock.calls.find(([key]) => key === 'key-full')[2])).toEqual([expect.objectContaining({ curation: 'Skip' })]);
  });

  it.each([['with no project open', false], ['once the user said yes', true]])('says which demos got saved marks when it is known which stay, %s (#2273)', async (_, project) => {
    const [full, short, other] = [demoOf('full', [1, 2]), cut('short', [1]), demoOf('other', [7])];
    const entryOf = (d) => ({ name: d.name, highlights: { 0: libraryEntry({ ...d.streaks[0], curation: 'Keep' }) } });
    const saved = { 'key-short': entryOf(short), 'key-other': entryOf(other) };
    [full, short, other].forEach((d) => d.streaks.forEach((s) => { s.source_key = d.file_key; }));
    let t;
    let answer;
    const library = createReviewLibrary({
      getDemos: () => t.demos, hasProjectFile: () => project, saveDelayMs: 0, log: () => {}, settled: () => t.copies.settled(),
      bridge: { get: async (keys) => Object.fromEntries(keys.filter((k) => saved[k]).map((k) => [k, saved[k]])), update: async () => {} },
      ask: () => new Promise((resolve) => { answer = resolve; }),
    });
    t = setup([full], { lookedUp: library.lookedUp, isBroughtIn: library.isBroughtIn });
    library.noteLoaded();
    showToast.mockClear();
    const add = async (...added) => {
      t.demos = [...t.demos, ...added];
      const looked = library.sync();
      await t.copies.settleAdded(added);
      answer?.(true);
      await looked;
      await t.copies.settled();
    };
    await add(short, other);
    expect(t.names()).toEqual(['full.dem', 'other.dem']);
    expect(full.streaks[0].curation).toBe('Keep');
    await vi.waitFor(() => expect(showToast.mock.calls.map(([text]) => text)).toEqual(['Brought in your saved Review marks: 1 highlight in other.dem.']));

    // The one demo that got any was left out: its own message names it.
    library.sync(); // as every change to the project does
    showToast.mockClear();
    t.toasts.length = 0;
    delete full.streaks[0].curation;
    const again = cut('short', [1]);
    again.streaks[0].source_key = 'key-short';
    await add(again);
    await new Promise((resolve) => { setTimeout(resolve, 5); });
    expect(showToast).not.toHaveBeenCalled();
    expect(t.toasts).toEqual([expect.stringMatching(/^short\.dem wasn't added: .*Your work moved over\.$/)]);
  });

  it('a mark set on the added demo since then is its own, and stays', async () => {
    const [short, full] = [cut('short', [1]), demoOf('full', [1, 2])];
    short.streaks[0].curation = 'Skip';
    full.streaks[0].curation = 'Maybe';
    const t = setup([short, full], { isBroughtIn: () => false });
    await t.copies.settleAdded([full]);
    expect(full.streaks[0].curation).toBe('Maybe');
  });

  it('of two demos added together, each with saved marks, the staying one keeps its own', async () => {
    const [short, full] = [cut('short', [1]), demoOf('full', [1, 2])];
    short.streaks[0].curation = 'Skip';
    full.streaks[0].curation = 'Maybe';
    const t = setup([short, full], { isBroughtIn: () => true });
    await t.copies.settleAdded([short, full]);
    expect(t.names()).toEqual(['full.dem']);
    expect(full.streaks[0].curation).toBe('Maybe');
    expect(t.logs.join('\n')).toContain('full.dem kept its own Review mark. The copy that left had: Review: Skip');
  });

  it('marks an earlier scan brought in are the project\'s own: they win over another project demo\'s', async () => {
    // Adding c makes b leave, and b's first highlight is also in a, which was there before.
    const [a, b, c] = [demoOf('a', [1, 5], { playback_frames: 300000 }), cut('b', [1, 2]), demoOf('c', [1, 2, 6])];
    a.streaks[0].curation = 'Maybe';
    b.streaks[0].curation = 'Skip';
    const t = setup([a, b, c], { isBroughtIn: () => true });
    await t.copies.settleAdded([c]);
    expect(t.names()).toEqual(['a.dem', 'c.dem']);
    expect(a.streaks[0].curation).toBe('Maybe');
    expect(t.logs.join('\n')).toContain('a.dem kept its own Review mark');
  });

  it('names a saved Skip that gave way to a tick as the Skip mark', async () => {
    const [short, full] = [cut('short', [1]), demoOf('full', [1, 2])];
    short.streaks[0].selected = true;
    full.streaks[0].curation = 'Skip';
    const t = setup([short, full], { isBroughtIn: () => true });
    await t.copies.settleAdded([full]);
    expect(t.logs.join('\n')).toContain("the project's work replaced the Skip mark saved earlier for full.dem");
  });

  it('the better of two project copies wins over a saved mark, not the last one moved', async () => {
    const [a, b, full] = [cut('a', [1], { playback_frames: 950 }), cut('b', [1], { playback_frames: 900 }), demoOf('full', [1, 2])];
    Object.assign(a.streaks[0], { curation: 'Keep', clipName: 'better' });
    Object.assign(b.streaks[0], { curation: 'Keep', clipName: 'worse' });
    full.streaks[0].curation = 'Maybe';
    const t = setup([a, b, full], { isBroughtIn: () => true });
    await t.copies.settleAdded([full]);
    expect(t.names()).toEqual(['full.dem']);
    expect(full.streaks[0]).toMatchObject({ curation: 'Keep', clipName: 'better' });
  });

  describe('two project copies, of which only the second has a mark (#2616)', () => {
    /** Both leave for `full`, just added with `saved` brought in, or `there` since; `first` moves first. */
    const settled = async (first, second, saved, there = saved) => {
      const [a, b, full] = [cut('a', [1], { playback_frames: 950 }), cut('b', [1], { playback_frames: 900 }), demoOf('full', [1, 2])];
      [[a, first], [b, second], [full, there]].forEach(([d, work]) => Object.assign(d.streaks[0], work));
      const as = workSignature(highlightOf(1, saved));
      const t = setup([a, b, full], { isBroughtIn: (s) => s === full.streaks[0] && workSignature(s) === as });
      await t.copies.settleAdded([full]);
      expect(t.names()).toEqual(['full.dem']);
      return { to: full.streaks[0], logs: t.logs.join('\n') };
    };

    it.each([
      ['a note', { notes: 'mine' }, { notes: 'mine' }],
      ['a tick', { selected: true }, { selected: true }],
    ])('its mark wins over the saved one, though the first copy moved %s there', async (_, first, kept) => {
      const { to, logs } = await settled(first, { curation: 'Keep' }, { curation: 'Maybe' });
      expect(to).toMatchObject({ curation: 'Keep', ...kept });
      expect(logs).toMatch(/the project's work replaced the Review mark saved earlier for full\.dem\. Saved was: Review: Maybe/);
      expect(logs).not.toContain('kept its own Review mark');
    });

    it('its Skip unticks nothing the first copy had ticked', async () => {
      const { to } = await settled({ selected: true }, { curation: 'Skip' }, { curation: 'Keep' });
      expect(to).toMatchObject({ curation: 'Keep', selected: true });
    });

    it('its note joins the first copy\'s, and the saved mark stays when neither has one', async () => {
      const { to } = await settled({ notes: 'one' }, { notes: 'two' }, { curation: 'Maybe', notes: 'old' });
      expect(to.curation).toBe('Maybe');
      expect(to.notes).toMatch(/^one[^]*two$/);
    });

    it.each([['still there', { notes: 'one' }], ['taken off since', {}]])('its note joins the first copy\'s when that is what was saved, %s', async (_, there) => {
      const { to } = await settled({ notes: 'one' }, { notes: 'two' }, { notes: 'one' }, there);
      expect(to.notes).toMatch(/^one[^]*two$/);
    });
  });

  it('copies marked differently leave the staying one unanswered, over a saved mark too (#1590)', async () => {
    const [a, b, full] = [cut('a', [1], { playback_frames: 950 }), cut('b', [1], { playback_frames: 900 }), demoOf('full', [1, 2])];
    a.streaks[0].curation = 'Keep';
    b.streaks[0].curation = 'Skip';
    full.streaks[0].curation = 'Maybe';
    const t = setup([a, b, full], { isBroughtIn: () => true });
    await t.copies.settleAdded([full]);
    expect(full.streaks[0].curation).toBeUndefined();
    expect(t.logs.join('\n')).toMatch(/replaced the Review mark saved earlier for full\.dem\. Saved was: Review: Maybe/);
    expect(t.logs.join('\n')).toContain('no mark put on full.dem, nor the tick of a marked copy, as the copies were marked differently: Keep in a.dem, Skip in b.dem');
  });

  it('a mark only saved for a demo just added doesn\'t count against the project\'s', async () => {
    const [a, b, full] = [cut('a', [1], { playback_frames: 950 }), cut('b', [1], { playback_frames: 900 }), demoOf('full', [1, 2])];
    a.streaks[0].curation = 'Keep';
    b.streaks[0].curation = 'Skip';
    const t = setup([a, b, full], { isBroughtIn: (s) => s === b.streaks[0] });
    await t.copies.settleAdded([b, full]);
    expect(full.streaks[0].curation).toBe('Keep');
  });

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
