import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ filesExist: vi.fn(), demosNotAsScanned: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./themed_confirm_turn.js', () => ({ confirmInTurn: vi.fn() }));
vi.mock('./queue_progress.js', () => ({ queueProgress: () => null }));

import { createQueueCoveredDemos } from './queue_covered_demos.js';
import { DEMO_JOB, beginDemoJob } from './queue_demo_jobs.js';
import { recordTake, resolveTake, streakUid } from './take_index.js';
import { demoOf, highlightOf } from './test_fixtures/recording_copies.js';

const damage = { read_up_to_secs: 700, bytes_unread: 9_000_000, reason: 'a gap' };
const stickOf = (ks, extra = {}) => demoOf('stick', ks, { playback_frames: 40000, damage, ...extra });

function setup(demos, { missing = [], checked = [], inGroup = false } = {}) {
  const t = { demos, takes: {}, checked, missing, held: false, logs: [], toasts: [], opened: [], replaced: [], redrawn: [] };
  t.copies = createQueueCoveredDemos({
    getDemos: () => t.demos,
    replaceDemos: (next) => { t.demos = next; t.checked = []; },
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
    const whole = demoOf('whole', [1, 2, 3]);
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
    const whole = demoOf('whole', [1, 2, 3]);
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
  });

  it('Undo leaves the project alone once the demos in it changed, or while they are in use', async () => {
    const stick = stickOf([1]);
    const whole = demoOf('whole', [1, 2]);
    const t = setup([stick, whole]);
    await t.copies.switchCopy(stick);
    const { undo } = t.toasts.at(-1);
    t.held = true;
    undo();
    expect(t.said()).toBe('Not now: a batch or a review is using these demos. You can switch once it has ended.');
    t.held = false;
    t.demos = [demoOf('elsewhere', [5])];
    undo();
    expect(t.said()).toBe("It can't be undone any more: the demos in the project changed.");
    expect(t.names()).toEqual(['elsewhere.dem']);
  });

  it('keeps the other copy\'s own answer, and says so', async () => {
    const stick = stickOf([marked(1, { curation: 'Keep' })]);
    const whole = demoOf('whole', [marked(1, { curation: 'Skip' })]);
    const t = setup([stick, whole]);
    await t.copies.switchCopy(stick);
    expect(whole.streaks[0].curation).toBe('Skip');
    expect(t.said()).toContain("didn't move over, because the copy that stays has its own");
  });

  it('brings work a damaged demo\'s last scan couldn\'t match, and Undo takes it back', async () => {
    const aside = { ...marked(3, { curation: 'Keep' }), source_key: 'key-stick' };
    const stick = stickOf([1], { setAside: [aside] });
    const whole = demoOf('whole', [1, 2, 3]);
    const t = setup([stick, whole]);
    expect(await t.copies.switchCopy(stick)).toBe(true);
    expect(whole.streaks[2].curation).toBe('Keep');
    expect(t.toasts).toHaveLength(1);
    t.toasts[0].undo();
    expect(whole.streaks[2].curation).toBeUndefined();
    expect(stick.setAside).toEqual([aside]);
  });

  it('switches nothing while work on it would have nowhere to go, or the files or the demos are not free', async () => {
    const lost = { ...marked(9, { curation: 'Keep' }), source_key: 'key-stick' };
    const lacking = setup([stickOf([1], { setAside: [lost] }), demoOf('whole', [1, 2])]);
    expect(await lacking.copies.switchCopy(lacking.demos[0])).toBe(false);
    expect(lacking.said()).toBe("Nothing was switched: stick.dem holds marks or notes from an earlier scan on highlights that whole.dem doesn't have.");

    const gone = setup([stickOf([1]), demoOf('whole', [1, 2])], { missing: ['C:\\demos\\whole.dem'] });
    expect(await gone.copies.switchCopy(gone.demos[0])).toBe(false);
    expect(gone.said()).toBe('Nothing was switched: the file of whole.dem is gone, or changed since it was scanned.');

    const busy = setup([stickOf([1]), demoOf('whole', [1, 2])]);
    busy.onLook = () => { busy.held = true; };
    expect(await busy.copies.switchCopy(busy.demos[0])).toBe(false);
    expect(busy.names()).toEqual(['stick.dem', 'whole.dem']);

    const repairing = setup([stickOf([1]), demoOf('whole', [1, 2])]);
    const endJob = beginDemoJob(repairing.demos[0].path, DEMO_JOB.REPAIR);
    expect(await repairing.copies.switchCopy(repairing.demos[0])).toBe(false);
    expect(repairing.said()).toBe('Not now: this demo is being split or repaired. You can switch once that has ended.');
    endJob();
  });
});

describe('Keep this one', () => {
  it('is saved in the project, and the better copy isn\'t said again', async () => {
    const stick = stickOf([1]);
    const t = setup([stick, demoOf('whole', [1, 2])]);
    expect(t.copies.betterOf(stick).better.name).toBe('whole.dem');
    await t.copies.keepCopy(stick);
    expect(t.copies.betterOf(stick)).toBeNull();
    expect(t.copies.getKept()).toEqual(['key-stick']);
    expect(t.redrawn).toEqual(['stick.dem']);
  });
});
