// Removing the demos under a group's heading (queue_actions.js's removeUnderHeading,
// #1111): always asked first, busy ones stay, and the other rows keep their ticks.
import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./take_index.js', () => ({ isDemoTracked: () => false }));
let ticked;
vi.mock('./master_pane.js', () => ({ getCheckedDemoPaths: () => ticked, setCheckedDemoPaths: vi.fn(), getVisibleDemos: () => [] }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn(async () => true), isDialogAbove: () => false }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./dialog_focus.js', () => ({ takeDialogFocus: vi.fn(), returnDialogFocus: vi.fn() }));
globalThis.document = { querySelector: () => null };

const { createQueueActions } = await import('./queue_actions.js');
const { themedConfirm } = await import('./themed_confirm.js');
const { showToast } = await import('./toast.js');
const { setCheckedDemoPaths } = await import('./master_pane.js');
const { logFrontendEvent } = await import('./ipc_bridge.js');
const { DEMO_JOB, beginDemoJob } = await import('./queue_demo_jobs.js');

const demo = (name) => ({ name, path: `C:/demos/${name}`, streaks: [] });
let demos;
const { removeUnderHeading } = createQueueActions({
  getDemos: () => demos, replaceDemos: (left) => { demos = left; }, saveProjectSession: vi.fn(), saveTargetLine: () => '',
});
const names = () => demos.map((d) => d.name);
const under = ['C:/demos/a.dem', 'C:/demos/b.dem'];

beforeEach(() => {
  vi.clearAllMocks();
  demos = ['a.dem', 'b.dem', 'c.dem'].map(demo);
  ticked = ['C:/demos/a.dem', 'C:/demos/c.dem'];
});

describe('removing the demos under a heading', () => {
  it('asks with the heading and the count, though none has work on it, and a No keeps them all', async () => {
    themedConfirm.mockResolvedValueOnce(false);
    await removeUnderHeading(under, 'dod_anzio');
    expect(themedConfirm).toHaveBeenCalledWith('Remove 2 demos under "dod_anzio" from the queue? The files stay on disk.', { title: 'Remove This Group', destructive: true });
    expect(names()).toEqual(['a.dem', 'b.dem', 'c.dem']);
    expect(logFrontendEvent).not.toHaveBeenCalled();
  });

  it('removes them on a Yes, says so, and leaves the other ticks', async () => {
    await removeUnderHeading(under, 'dod_anzio');
    expect(names()).toEqual(['c.dem']);
    expect(setCheckedDemoPaths).toHaveBeenCalledWith(['C:/demos/c.dem']);
    expect(showToast).toHaveBeenCalledWith('Removed 2 demos from the queue.', 'success');
    expect(logFrontendEvent).toHaveBeenCalledWith('[queue] Heading menu: removed 2 demos under "dod_anzio". a.dem, b.dem');
  });

  it('keeps one that a split started on while it asked', async () => {
    let end;
    themedConfirm.mockImplementationOnce(async () => {
      end = beginDemoJob('C:/demos/b.dem', DEMO_JOB.SPLIT);
      return true;
    });
    await removeUnderHeading(under, 'dod_anzio');
    expect(names()).toEqual(['b.dem', 'c.dem']);
    end();
  });
});
