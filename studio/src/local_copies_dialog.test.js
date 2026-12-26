import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));

const { roomLine, progressText } = await import('./local_copies_dialog.js');
const { STRINGS } = await import('./strings.js');

const S = STRINGS.LOCAL_COPIES;
const MB = 1024 ** 2;
const GB = 1024 ** 3;
const room = (more = {}) => ({
  exists: true, on_google_drive: false, free_bytes: 10 * GB, needed_bytes: 240 * MB, headroom_bytes: GB, ...more,
});
const line = (more) => roomLine({ folder: 'C:\\Games\\dod', room: room(more) });

describe('the line under the folder the copies go to', () => {
  it('says what the copies need and what the drive has', () => {
    expect(line()).toEqual({ text: '240.0 MB to copy, 10.00 GB free.', canCopy: true, warn: false });
  });

  it('refuses a drive the copies would leave less than the spare space on', () => {
    const free = GB + 240 * MB;
    expect(line({ free_bytes: free }).canCopy).toBe(true);
    const short = line({ free_bytes: free - 1 });
    expect(short).toMatchObject({ canCopy: false, warn: true });
    expect(short.text).toContain('Not enough space');
    expect(short.text).toContain('(Studio leaves 1.00 GB spare)');
  });

  it('refuses a folder that is gone, on Google Drive itself, or not picked', () => {
    expect(line({ exists: false })).toEqual({ text: S.FOLDER_GONE, canCopy: false, warn: true });
    expect(line({ on_google_drive: true })).toEqual({ text: S.FOLDER_ON_DRIVE, canCopy: false, warn: true });
    expect(roomLine({ folder: '', room: null })).toEqual({ text: S.PICK_A_FOLDER, canCopy: false, warn: true });
  });

  it('waits for the look at the folder, and lets the copy try when the space is unknown', () => {
    expect(roomLine({ folder: 'C:\\a', room: null, checking: true }).canCopy).toBe(false);
    expect(roomLine({ folder: 'C:\\a', room: null }).canCopy).toBe(true);
    expect(line({ free_bytes: null })).toEqual({ text: '240.0 MB to copy.', canCopy: true, warn: false });
  });

  it('says so when the folder has the demos already', () => {
    expect(line({ needed_bytes: 0, free_bytes: 0 })).toEqual({ text: S.NOTHING_TO_COPY, canCopy: true, warn: false });
  });
});

describe('the progress line', () => {
  const at = (more = {}) => progressText({
    step: 'copying', file: 'carp.dem', demo: 2, demos: 3, done_bytes: 120 * MB, total_bytes: 240 * MB, ...more,
  });

  it('names the demo, its place among several, and the bytes', () => {
    expect(at()).toBe('carp.dem (2 of 3): 120.0 MB of 240.0 MB');
    expect(at({ demo: 1, demos: 1 })).toBe('carp.dem: 120.0 MB of 240.0 MB');
  });

  it('says when it compares a file that is there', () => {
    expect(at({ step: 'comparing' })).toBe('Checking the carp.dem that is already there: 120.0 MB of 240.0 MB');
  });
});
