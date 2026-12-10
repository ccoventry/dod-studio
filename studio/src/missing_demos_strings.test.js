import { describe, it, expect } from 'vitest';
import { STRINGS } from './strings.js';
import { toastReadMs } from './toast_time.js';

const S = STRINGS.MISSING_DEMOS;

describe('the missing demos’ texts for one demo and for many', () => {
  it('the lists of moved demos', () => {
    expect(S.movedMessage(1)).toBe('A missing demo was found somewhere else. It has the same size and the same start as the file that was scanned.');
    expect(S.movedMessage(3)).toBe("3 missing demos were found somewhere else. Each has the same size and the same start as the file that was scanned. Untick any you don't want.");
    expect(S.othersMessage(1, 'z.dem')).toMatch(/^Another missing demo was found near z\.dem\. It has the same size/);
    expect(S.othersMessage(2, 'z.dem')).toMatch(/^2 other missing demos were found near z\.dem\. Each has .* Untick any/);
  });

  it('files in the cloud', () => {
    expect(S.onlineOnlyNote(1)).toMatch(/^A file that may be a missing demo is in the cloud, and checking it could download all of it\. Use Locate… to pick it/);
    expect(S.onlineOnlyNote(4)).toMatch(/^Files that may be 4 of the missing demos are in the cloud, and checking them .* pick them/);
    expect(S.othersOnlineOnly(1)).toMatch(/^Another missing demo may have moved along with it, but the file is in the cloud/);
    expect(S.othersOnlineOnly(2)).toMatch(/^2 other missing demos may have moved along with it, but the files are in the cloud/);
  });

  it('a search that stopped early', () => {
    expect(S.searchStoppedNote(1)).toBe('The search stopped early, so a copy may be in folders it did not reach. Use Locate… to pick the file.');
    expect(S.searchStoppedNote(2)).toBe('The search stopped early, so copies may be in folders it did not reach. Use Locate… to pick the files.');
  });
});

describe('toastReadMs', () => {
  it('gives a short text 8 s and a long one the time to read it', () => {
    expect(toastReadMs('a.dem is back.')).toBe(8000);
    const long = [S.result({ missing: 3 }), S.searchStoppedNote(3), S.onlineOnlyNote(3)].join(' ');
    expect(long.length).toBeGreaterThan(290);
    expect(toastReadMs(long)).toBeGreaterThan(18000);
  });
});
