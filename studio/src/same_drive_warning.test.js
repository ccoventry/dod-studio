import { describe, it, expect, vi, beforeEach } from 'vitest';

// The backend's capture_folder_drives, stood in for: each call takes the next
// of `answers` (a function of the list), and `calls` keeps the lists asked.
const drives = vi.hoisted(() => ({ answers: [], calls: [] }));
vi.mock('./ipc_bridge.js', () => ({
  captureFolderDrives: (list) => {
    drives.calls.push(list);
    return drives.answers.shift()(list);
  },
}));

import { sameDriveLines } from './same_drive_warning.js';

/** A promise and the function that resolves it, for an answer that comes late. */
function later() {
  let resolve;
  const promise = new Promise((r) => { resolve = r; });
  return { promise, resolve };
}

describe("the settings' same-drive warning (#2056)", () => {
  beforeEach(() => {
    drives.answers = [];
    drives.calls = [];
  });

  it('names the drive a folder lands on past a junction, not its own letter', async () => {
    drives.answers = [async () => ['F:\\', 'F:\\']];
    const lines = await sameDriveLines(['G:\\Caps', 'F:\\More'], 'captures');
    expect(drives.calls).toEqual([['G:\\Caps', 'F:\\More']]);
    expect(lines).toHaveLength(1);
    expect(lines[0]).toContain('F:\\More is on F:, like G:\\Caps above it');
  });

  it('shows nothing for two folders on one letter that land on two drives', async () => {
    drives.answers = [async () => ['F:\\', 'G:\\']];
    expect(await sameDriveLines(['G:\\Caps', 'G:\\Other'], 'captures')).toEqual([]);
  });

  it("goes by each path's own letter when the drives can't be asked", async () => {
    drives.answers = [async () => { throw new Error('no backend'); }];
    const lines = await sameDriveLines(['G:\\Caps', 'G:\\Other'], 'clips');
    expect(lines).toHaveLength(1);
    expect(lines[0]).toContain('G:\\Other is on G:, like G:\\Caps above it');
  });

  it("draws the later of two quick changes when the first one's answer comes last", async () => {
    const slow = later();
    drives.answers = [() => slow.promise, async () => ['G:\\', 'H:\\']];
    const first = sameDriveLines(['G:\\Caps', 'F:\\More'], 'captures');
    const second = sameDriveLines(['G:\\Caps', 'H:\\New'], 'captures');
    expect(await second).toEqual([]);
    slow.resolve(['F:\\', 'F:\\']);
    expect(await first).toBeNull();
  });

  it("isn't stopped by an ask of the other list in between", async () => {
    const slow = later();
    drives.answers = [() => slow.promise, async () => ['D:\\']];
    const captures = sameDriveLines(['G:\\Caps', 'F:\\More'], 'captures');
    expect(await sameDriveLines(['D:\\Clips'], 'clips')).toEqual([]);
    slow.resolve(['F:\\', 'F:\\']);
    const lines = await captures;
    expect(lines).toHaveLength(1);
    expect(lines[0]).toContain('F:\\More is on F:');
  });
});
