import { describe, it, expect, vi } from 'vitest';
import { STRINGS } from './strings.js';
import { crashWhat, crashTimeText, newestCrash, crashToastText, crashReportForm } from './crash_notice_logic.js';

const R = STRINGS.REPORT;
const NOW = new Date(2026, 11, 20, 21, 50, 0);
const at = (h, m, day = 20) => Math.floor(new Date(2026, 11, day, h, m, 0).getTime() / 1000);
const GAME = { id: 'crash_1.dmp', source: 'game', at_unix_secs: at(21, 42), detail: 'access violation (0xc0000005) at client.dll+0x225cc', dump: 'D/crash_1.dmp' };
const STUDIO = { id: 'panic-1', source: 'studio', at_unix_secs: at(20, 5), detail: 'index 7 out of range', dump: null };

describe('the crash prompt\'s words', () => {
  it('names what closed', () => {
    expect(crashWhat(GAME)).toBe(R.CRASH_WHAT_GAME);
    expect(crashWhat(STUDIO)).toBe(R.CRASH_WHAT_STUDIO);
  });

  it('gives a clock time for a crash today and the date for an older one', () => {
    expect(crashTimeText(GAME.at_unix_secs, NOW)).not.toMatch(/2026/);
    expect(crashTimeText(at(9, 5, 18), NOW)).toBe('2026-12-18 09:05');
  });

  it('asks about the newest crash and counts the rest', () => {
    expect(newestCrash([STUDIO, GAME])).toBe(GAME);
    expect(newestCrash([])).toBe(null);
    const text = crashToastText([STUDIO, GAME], NOW);
    expect(text.startsWith(`${R.CRASH_WHAT_GAME} closed unexpectedly at `)).toBe(true);
    expect(text).toContain(R.crashMore(1));
    expect(crashToastText([GAME], NOW)).not.toContain(R.crashMore(1));
    expect(crashToastText([], NOW)).toBe('');
  });

  it('ends its sentence with one full stop, also after a time that has its own', () => {
    const clock = vi.spyOn(Date.prototype, 'toLocaleTimeString');
    try {
      for (const [time, end] of [['8:27 p.m.', '8:27 p.m.'], ['8:27 PM', '8:27 PM.']]) {
        clock.mockReturnValue(time);
        expect(crashToastText([GAME], NOW)).toContain(`at ${end} Report it?`);
        expect(crashToastText([STUDIO, GAME], NOW)).toContain(`at ${end} ${R.crashMore(1)} Report it?`);
        expect(crashReportForm({ ...GAME, detail: null }, NOW).description).toContain(`at ${end}\n`);
        expect(crashReportForm(GAME, NOW).description).toContain(`at ${time} (${GAME.detail}).\n`);
      }
    } finally {
      clock.mockRestore();
    }
  });

  it('fills the report with where it happened and the crash\'s own line', () => {
    const game = crashReportForm(GAME, NOW);
    expect(game.where).toBe('game');
    expect(game.crashId).toBe('crash_1.dmp');
    expect(game.description).toContain('(access violation (0xc0000005) at client.dll+0x225cc)');
    expect(crashReportForm(STUDIO, NOW).where).toBe('studio');
    expect(crashReportForm({ ...GAME, detail: null }, NOW).description).not.toContain('()');
  });
});
