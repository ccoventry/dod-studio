// The open project's folders reach the backend once each (#1529).

import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), setProjectFolders: vi.fn(async () => {}), renameProject: vi.fn(async () => {}) }));

const { sendProjectFolders, sendProjectRename, resetProjectFolders } = await import('./project_folders.js');
const ipc = await import('./ipc_bridge.js');

const block = { folders: { pc: { destinations: ['E:/own'], exports: [] } } };

beforeEach(() => {
  resetProjectFolders();
  vi.mocked(ipc.setProjectFolders).mockReset().mockResolvedValue(undefined);
  vi.mocked(ipc.logFrontendEvent).mockClear();
});

describe('sendProjectFolders', () => {
  it('sends the same folders once', () => {
    sendProjectFolders('a', block, 'pc');
    sendProjectFolders('a', block, 'pc');
    expect(ipc.setProjectFolders).toHaveBeenCalledTimes(1);
    expect(ipc.setProjectFolders).toHaveBeenCalledWith('a', ['E:/own'], []);
  });

  it('says none is open for a session with no settings of its own yet', () => {
    sendProjectFolders('a', null, 'pc');
    expect(ipc.setProjectFolders).toHaveBeenCalledWith(null, [], []);
  });

  it('logs a failure, and sends them again next time', async () => {
    vi.mocked(ipc.setProjectFolders).mockRejectedValueOnce(new Error('gone'));
    sendProjectFolders('a', block, 'pc');
    await vi.waitFor(() => expect(ipc.logFrontendEvent).toHaveBeenCalled());
    expect(vi.mocked(ipc.logFrontendEvent).mock.calls[0][0]).toContain('gone');
    sendProjectFolders('a', block, 'pc');
    expect(ipc.setProjectFolders).toHaveBeenCalledTimes(2);
  });
});

describe('sendProjectRename', () => {
  it('logs a failure, naming the file', async () => {
    vi.mocked(ipc.renameProject).mockRejectedValueOnce(new Error('gone'));
    sendProjectRename('an-id', 'D:/p/new.dodstudio');
    await vi.waitFor(() => expect(ipc.logFrontendEvent).toHaveBeenCalled());
    expect(ipc.renameProject).toHaveBeenCalledWith('an-id', 'D:/p/new.dodstudio');
    const [line] = vi.mocked(ipc.logFrontendEvent).mock.calls[0];
    expect(line).toContain('D:/p/new.dodstudio');
    expect(line).toContain('gone');
  });
});
