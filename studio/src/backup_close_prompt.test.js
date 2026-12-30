import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: () => {} }));
vi.mock('./themed_confirm.js', () => ({ themedConfirm: async () => true }));
vi.mock('./backup_pane.js', () => ({ isBackingUp: () => false, stopBackup: async () => {} }));

const { confirmCloseDuringBackup } = await import('./backup_close_prompt.js');

const never = () => new Promise(() => {});
const running = { isRunning: () => true, log: () => {} };

describe('closing during a backup (#1331)', () => {
  it('asks nothing when nothing is backed up', async () => {
    const confirm = vi.fn();
    expect(await confirmCloseDuringBackup({ confirm })).toBe(true);
    expect(confirm).not.toHaveBeenCalled();
  });

  it('keeps Studio open, and the backup going, on Keep open', async () => {
    const stop = vi.fn();
    expect(await confirmCloseDuringBackup({ ...running, stop, confirm: async () => false })).toBe(false);
    expect(stop).not.toHaveBeenCalled();
  });

  it('stops the backup before it lets Studio close', async () => {
    const order = [];
    const stop = async () => { await null; order.push('stopped'); };
    expect(await confirmCloseDuringBackup({ ...running, stop, confirm: async () => true, wait: never })).toBe(true);
    expect(order).toEqual(['stopped']);
  });

  it('does not wait forever for a drive that hangs', async () => {
    expect(await confirmCloseDuringBackup({ ...running, stop: never, confirm: async () => true, wait: async () => {} })).toBe(true);
  });
});
