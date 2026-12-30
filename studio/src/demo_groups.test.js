// The demo-groups question (#1646) is the needs-attention panel's (#2065):
// demo_groups.js lists the sets to ask about and takes the answer. It waits
// while Rescan Recent Sessions opens projects in the background (#1663), and
// is asked once that is over.

import { describe, it, expect, vi, beforeEach } from 'vitest';

// What master_pane.js is handed to draw the groups, and the last menu opened.
let queueGroups;
let menuOpened;
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./master_pane.js', () => ({ setDemoGroupBadge: () => {}, setQueueGroups: (wiring) => { queueGroups = wiring; }, removeQueuedDemo: vi.fn() }));
vi.mock('./context_menu.js', () => ({ createContextMenu: () => ({ open(options) { menuOpened = options; } }) }));
vi.mock('./take_index.js', () => ({ isDemoTracked: () => false }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ setDetailGroupParts: () => {} }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
const openFolder = vi.fn();
vi.mock('./demo_menu_actions.js', () => ({ copyOfDemo: vi.fn(), createDemoFileActions: () => ({ openFolder }) }));

const { createDemoGroups } = await import('./demo_groups.js');
const { DECISION } = await import('./demo_groups_logic.js');
const { logFrontendEvent } = await import('./ipc_bridge.js');

const { showToast } = await import('./toast.js');
const { removeQueuedDemo } = await import('./master_pane.js');
const { copyOfDemo } = await import('./demo_menu_actions.js');
const { DEMO_JOB, beginDemoJob } = await import('./queue_demo_jobs.js');

const demo = (n) => ({ path: `C:/demos/p${n}.dem`, name: `p${n}.dem`, file_key: `100${n}-abc${n}` });
const demos = [demo(1), demo(2)];
const grouping = {
  split_halves: [{ paths: [demo(1).path, demo(2).path], confidence: 'Strong', reason: 'test', recorder_name: 'm00cat', map: 'dod_anzio', server: 'srv' }],
};

describe('the group question while Rescan Recent Sessions runs', () => {
  const make = (isQuiet) => createDemoGroups({ getDemos: () => demos, markDirty: () => {}, renderQueue: () => {}, isQuiet });

  it('is not asked while the batch runs', () => {
    const groups = make(() => true);
    groups.offer(grouping);
    expect(groups.offers()).toEqual([]);
  });

  it('is asked otherwise, naming the demos', () => {
    const groups = make(() => false);
    groups.offer(grouping);
    expect(groups.offers().map((s) => s.demos.map((d) => d.name))).toEqual([['p1.dem', 'p2.dem']]);
  });

  it('is asked for the session the batch reopens once it is over', () => {
    let quiet = true;
    const groups = make(() => quiet);
    groups.offer(grouping);
    quiet = false;
    groups.setState(undefined); // the reopened session's load
    groups.offer(grouping);
    expect(groups.offers()).toHaveLength(1);
  });
});

describe('answering the group question in the panel', () => {
  let renders;
  let groups;
  beforeEach(() => {
    renders = 0;
    groups = createDemoGroups({ getDemos: () => demos, markDirty: () => {}, renderQueue: () => { renders += 1; }, isQuiet: () => false });
    groups.offer(grouping);
  });

  it('Not now puts the set off until the project is opened again', () => {
    groups.answer(groups.offers()[0], null);
    expect(groups.offers()).toEqual([]);
    groups.setState(undefined);
    groups.offer(grouping);
    expect(groups.offers()).toHaveLength(1);
  });

  it('Group is saved and ends the question', () => {
    groups.answer(groups.offers()[0], DECISION.GROUPED);
    expect(groups.offers()).toEqual([]);
    expect(groups.getState()[0].decision).toBe(DECISION.GROUPED);
  });

  it('Never is saved and ends the question', () => {
    groups.answer(groups.offers()[0], DECISION.NEVER);
    expect(groups.offers()).toEqual([]);
    expect(groups.getState()[0].decision).toBe(DECISION.NEVER);
  });

  it('tells the panel to draw when the question appears', () => {
    expect(renders).toBe(1); // offer() in beforeEach
  });

  it('tells the panel to draw when the question is answered', () => {
    const before = renders;
    groups.answer(groups.offers()[0], null);
    expect(renders).toBeGreaterThan(before);
  });

  it('writes the offer to the activity log once, and again for a reopened session', () => {
    const offered = () => logFrontendEvent.mock.calls.filter(([line]) => line.includes('offered')).length;
    const before = offered();
    groups.offer(grouping);
    expect(offered()).toBe(before);
    groups.setState(undefined);
    groups.offer(grouping);
    expect(offered()).toBe(before + 1);
  });

  it('lists nothing when a part has left the queue', () => {
    demos.pop();
    expect(groups.offers()).toEqual([]);
    demos.push(demo(2));
  });
});

describe('a grouped part replaced by its repaired demo (#2081)', () => {
  const repaired = { path: 'C:/demos/p2_repaired.dem', name: 'p2_repaired.dem', file_key: '2002-fixed' };
  const regrouped = {
    split_halves: [{ ...grouping.split_halves[0], paths: [demo(1).path, repaired.path] }],
  };

  it('keeps the group, and the question does not come back', () => {
    let queue = [demo(1), demo(2)];
    const groups = createDemoGroups({ getDemos: () => queue, markDirty: () => {}, renderQueue: () => {}, isQuiet: () => false });
    groups.offer(grouping);
    groups.answer(groups.offers()[0], DECISION.GROUPED);
    queue = [demo(1), repaired];
    groups.replacePart(demo(2), repaired);
    groups.offer(regrouped);
    expect(groups.offers()).toEqual([]);
    expect(groups.getState()).toEqual([{ keys: [demo(1).file_key, repaired.file_key], paths: [demo(1).path, repaired.path], decision: DECISION.GROUPED }]);
  });

  it('replacing a grouped part logs one line naming both demos', () => {
    let queue = [demo(1), demo(2)];
    const groups = createDemoGroups({ getDemos: () => queue, markDirty: () => {}, renderQueue: () => {}, isQuiet: () => false });
    groups.offer(grouping);
    groups.answer(groups.offers()[0], DECISION.GROUPED);
    queue = [demo(1), repaired];
    logFrontendEvent.mockClear();
    expect(groups.replacePart(demo(2), repaired)).toBe(true);
    expect(logFrontendEvent.mock.calls).toEqual([['[demo groups] grouped: p2_repaired.dem takes the place of p2.dem']]);
  });

  it('a group shown open stays open', () => {
    let queue = [demo(1), demo(2)];
    const groups = createDemoGroups({ getDemos: () => queue, markDirty: () => {}, renderQueue: () => {}, isQuiet: () => false });
    groups.offer(grouping);
    groups.answer(groups.offers()[0], DECISION.GROUPED);
    queueGroups.toggle(queueGroups.viewOf(queue[0]));
    queue = [demo(1), repaired];
    groups.replacePart(demo(2), repaired);
    expect(queueGroups.isExpanded(queueGroups.viewOf(queue[0]))).toBe(true);
  });

  it('replacing a part of no group logs nothing, and says no place was taken', () => {
    const groups = createDemoGroups({ getDemos: () => [demo(1), demo(2)], markDirty: () => {}, renderQueue: () => {}, isQuiet: () => false });
    logFrontendEvent.mockClear();
    expect(groups.replacePart(demo(2), repaired)).toBe(false);
    expect(logFrontendEvent).not.toHaveBeenCalled();
  });
});

describe('a half\'s right-click menu', () => {
  it('reviews every part, and opens and copies the first one', () => {
    const startReview = vi.fn();
    vi.stubGlobal('document', { querySelector: () => ({ value: 'all' }) });
    const groups = createDemoGroups({ getDemos: () => demos, markDirty: () => {}, renderQueue: () => {}, startReview });
    groups.offer(grouping);
    groups.answer(groups.offers()[0], DECISION.GROUPED);
    queueGroups.openMenu(queueGroups.viewOf(demos[0]), { at: {}, row: { classList: { add() {}, remove() {} } } });
    expect(menuOpened.items.map((i) => i.label)).toEqual([
      'Review this half', undefined, 'Open Folder in Explorer', 'Copy Demo Name', undefined, 'Ungroup this half', undefined, 'Remove all parts from Queue',
    ]);
    const choose = (label) => menuOpened.items.find((i) => i.label === label).onSelect();
    choose('Review this half');
    expect(startReview).toHaveBeenCalledWith([demos[0].path, demos[1].path], { covers: 'all' });
    choose('Open Folder in Explorer');
    expect(openFolder).toHaveBeenCalledWith(demos[0]);
    choose('Copy Demo Name');
    expect(copyOfDemo).toHaveBeenCalledWith('p1.dem', 'Demo name', demos[0]);
    vi.unstubAllGlobals();
  });

  it('opens the folder of the first part that is there, and dims both with every part missing', () => {
    const parts = [{ ...demos[0] }, { ...demos[1] }];
    const groups = createDemoGroups({ getDemos: () => parts, markDirty: () => {}, renderQueue: () => {} });
    groups.offer(grouping);
    groups.answer(groups.offers()[0], DECISION.GROUPED);
    parts[0].missing = true;
    const openIt = () => {
      queueGroups.openMenu(queueGroups.viewOf(parts[1]), { at: {}, row: { classList: { add() {}, remove() {} } } });
      return ['Review this half', 'Open Folder in Explorer'].map((label) => menuOpened.items.find((i) => i.label === label));
    };
    const [review, folder] = openIt();
    expect([review.disabled, folder.disabled]).toEqual([false, false]);
    folder.onSelect();
    expect(openFolder).toHaveBeenLastCalledWith(parts[1]);
    parts[1].missing = true;
    expect(openIt().map((i) => i.disabled)).toEqual(Array(2).fill('The demo file is missing. Use Locate demo first.'));
  });
});

describe('removing a group', () => {
  it('keeps every part while one is being split, and the toast says the group was not removed (#2137)', () => {
    const groups = createDemoGroups({ getDemos: () => demos, markDirty: () => {}, renderQueue: () => {}, isQuiet: () => false });
    groups.offer(grouping);
    groups.answer(groups.offers()[0], DECISION.GROUPED);
    const row = { classList: { add() {}, remove() {} } };
    queueGroups.openMenu(queueGroups.viewOf(demos[0]), { at: {}, row });
    const remove = menuOpened.items.at(-1).onSelect;
    const end = beginDemoJob(demos[1].path, DEMO_JOB.SPLIT);
    remove();
    expect(removeQueuedDemo).not.toHaveBeenCalled();
    expect(showToast.mock.lastCall[0]).toBe('The group was not removed. "p2.dem" stays in the queue while it is being split or its maps are added. Remove it once that ends.');
    end();
    remove();
    expect(removeQueuedDemo).toHaveBeenCalledTimes(2);
  });
});
