import { describe, it, expect, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));

import { invoke } from '@tauri-apps/api/core';
import { demosNotAsScanned, followRelocatedDemos } from './ipc_bridge.js';

// Demos leave the queue on this answer (#1963), so a file that can't be read
// must not pass as unchanged, nor a failed check as "none changed".
describe('demosNotAsScanned', () => {
  const demos = [{ path: 'C:/demos/a.dem', file_key: 'k' }];

  it('asks for the unreadable files too', async () => {
    invoke.mockResolvedValueOnce(['C:/demos/a.dem']);
    expect(await demosNotAsScanned(demos)).toEqual(['C:/demos/a.dem']);
    expect(invoke).toHaveBeenCalledWith('changed_demos', { demos, unreadableToo: true });
  });

  it('resolves null when the check fails', async () => {
    vi.spyOn(console, 'error').mockImplementationOnce(() => {});
    invoke.mockRejectedValueOnce('no disk');
    expect(await demosNotAsScanned(demos)).toBeNull();
  });
});

// A failed follow of relocated demos' cache entries (#1973) is in the
// activity log with its error, not only the console.
describe('followRelocatedDemos', () => {
  it('a failed follow is logged with its error', async () => {
    vi.spyOn(console, 'error').mockImplementationOnce(() => {});
    invoke.mockRejectedValueOnce('no disk');
    const moves = [{ from: 'C:/old/a.dem', to: 'E:/new/a.dem', file_key: 'k' }];
    expect(await followRelocatedDemos(moves)).toBeNull();
    await vi.waitFor(() => expect(invoke).toHaveBeenCalledWith(
      'log_frontend_event', { message: expect.stringContaining('no disk') },
    ));
  });
});
