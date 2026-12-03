// The demo-groups question (#1646) waits while Rescan Recent Sessions opens
// projects in the background (#1663), and is asked once it is over.

import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./master_pane.js', () => ({ setDemoGroupBadge: () => {}, setQueueGroups: () => {}, removeQueuedDemo: () => {} }));
vi.mock('./context_menu.js', () => ({ createContextMenu: () => ({ open() {} }) }));
vi.mock('./take_index.js', () => ({ isDemoTracked: () => false }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: vi.fn() }));
vi.mock('./detail_pane.js', () => ({ setDetailGroupParts: () => {} }));
vi.mock('./toast.js', () => ({ showToast: vi.fn(() => ({ isConnected: true, remove() {} })) }));

const { createDemoGroups } = await import('./demo_groups.js');
const { showToast } = await import('./toast.js');

const demo = (n) => ({ path: `C:/demos/p${n}.dem`, name: `p${n}.dem`, file_key: `100${n}-abc${n}` });
const grouping = {
  split_halves: [{ paths: [demo(1).path, demo(2).path], confidence: 'Strong', reason: 'test', recorder_name: 'm00cat', map: 'dod_anzio', server: 'srv' }],
};

describe('the group question while Rescan Recent Sessions runs', () => {
  beforeEach(() => showToast.mockClear());

  const make = (isQuiet) => createDemoGroups({ getDemos: () => [demo(1), demo(2)], markDirty: () => {}, renderQueue: () => {}, isQuiet });

  it('is not asked while the batch runs', () => {
    make(() => true).offer(grouping);
    expect(showToast).not.toHaveBeenCalled();
  });

  it('is asked otherwise', () => {
    make(() => false).offer(grouping);
    expect(showToast).toHaveBeenCalledTimes(1);
  });

  it('is asked for the session the batch reopens once it is over', () => {
    let quiet = true;
    const groups = make(() => quiet);
    groups.offer(grouping);
    quiet = false;
    groups.setState(undefined); // the reopened session's load
    groups.offer(grouping);
    expect(showToast).toHaveBeenCalledTimes(1);
  });
});
