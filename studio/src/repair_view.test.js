import { describe, it, expect } from 'vitest';
import {
  isDamagedDemo, repairProgressView, gapsText, repairResultText, repairGapsTitle, breaksAtCell, repairFailedText, repairFailedToast,
} from './repair_view.js';
import { repairError } from './repair_error.js';
import { STRINGS } from './strings.js';

describe('breaksAtCell', () => {
  const size = (bytes) => `${bytes} B`;

  it('tells a file cut off before its end apart from a gap (#1983)', () => {
    const cut = breaksAtCell({ after_secs: 410.2, bytes_unread: 20, no_directory: true, cut_at_hole: true }, size);
    expect(cut.text).toBe('6:50, cut off (20 B unread)');
    expect(cut.title).toBe("Damaged demo: cut off at 6:50. It plays up to there. Repair it if it won't open from the game's console.");
    const short = breaksAtCell({ after_secs: 410.2, bytes_unread: 20, no_directory: true, cut_at_hole: true, missing_end: true }, size);
    expect(short.title).toBe(STRINGS.REPAIR.cutOffTitle('6:50', true));
    const list = breaksAtCell({ after_secs: 308.7, bytes_unread: 0, no_directory: true, cut_at_hole: true, all_there: true }, size);
    expect(list.text).toBe('No gap, the list of its parts');
    expect(list.title).toContain('The recording is all there');
    const gap = breaksAtCell({ after_secs: 39.2, bytes_unread: 300, no_directory: false, cut_at_hole: false }, size);
    expect(gap.text).toBe('0:39 (300 B unread)');
    expect(gap.title).toBe(STRINGS.REPAIR.breaksTitle());
    // A gap in a file that was also cut off later is a gap where it breaks.
    const both = breaksAtCell({ after_secs: 39.2, bytes_unread: 300, no_directory: true, cut_at_hole: false }, size);
    expect(both.text).toBe('0:39 (300 B unread)');
    const bothShort = breaksAtCell({ after_secs: 39.2, bytes_unread: 300, no_directory: true, cut_at_hole: false, missing_end: true }, size);
    expect(bothShort.title).toBe(STRINGS.REPAIR.breaksTitle(true));
    expect(bothShort.title).toContain('a full copy of the demo can');
  });
});

const repaired = {
  verdict: 'repaired',
  written: 'D:/demos/match_repaired.dem',
  holes: [
    { before_secs: 39.2, after_secs: 68.6, lost_secs: 29.4, bytes_skipped: 1 },
    { before_secs: 816.3, after_secs: 828.8, lost_secs: 12.5, bytes_skipped: 1 },
  ],
  seconds_lost: 41.9,
  percent_kept: 96.71,
  ends_at_last_hole: false,
  reasons: [],
};

describe('isDamagedDemo', () => {
  it('is a demo the scan found damaged', () => {
    expect(isDamagedDemo({ damage: { read_up_to_secs: 507 } })).toBe(true);
  });
  it('is not a whole demo, nor one from an older scan', () => {
    expect(isDamagedDemo({ damage: null })).toBe(false);
    expect(isDamagedDemo({})).toBe(false);
  });
});

describe('repairProgressView', () => {
  it('names the step and the whole repair\'s percentage', () => {
    expect(repairProgressView({ step: 'reading', fraction: 0.355 }))
      .toEqual({ pct: 36, text: 'Reading the recording… 36%' });
  });
  it('starts on the first step before any progress arrives', () => {
    expect(repairProgressView(null)).toEqual({ pct: 0, text: 'Finding the gaps… 0%' });
  });
});

describe('gapsText', () => {
  it('lists each gap with the seconds it lost', () => {
    expect(gapsText(repaired.holes)).toBe('0:39–1:08 (29 s), 13:36–13:48 (13 s)');
  });
});

describe('repairResultText', () => {
  it('says a connection stall was put right, with no gaps to count (#2297)', () => {
    expect(repairResultText({ verdict: 'repaired', written: 'C:\\d\\a_repaired.dem', holes: [], seconds_lost: 0, percent_kept: 100, ends_at_last_hole: false, stall_updates: 16 }))
      .toBe('Repaired: the connection stall in it no longer stops the game. Saved as a_repaired.dem.');
    // Beside gaps, the gaps are what was lost.
    expect(repairResultText({ ...repaired, stall_updates: 16 })).toBe(repairResultText(repaired));
  });

  it('says how many gaps, how much was lost and the file it saved', () => {
    expect(repairResultText(repaired))
      .toBe('Repaired: 2 gaps cut out (in all 42 s of recording lost, 96.7% kept). Saved as match_repaired.dem.');
  });
  it('says when the recording breaks once more after the last gap and the rest could not be read', () => {
    expect(repairResultText({ ...repaired, ends_at_last_hole: true })).toMatch(/breaks once more and the rest could not be read, so/);
  });
  it('lists no gap for damage that runs to the end, only where the repair ends', () => {
    const text = repairResultText({ ...repaired, holes: [], seconds_lost: 0, percent_kept: 98.2, ends_at_last_hole: true });
    expect(text).toBe('Repaired: the recording breaks and the rest could not be read, so the repair ends at the break (98.2% kept). Saved as match_repaired.dem.');
  });
  it('says so when only the directory was damaged, and rounds the share kept down', () => {
    const whole = { ...repaired, holes: [], seconds_lost: 0, percent_kept: 100 };
    expect(repairResultText(whole)).toMatch(/nothing of the recording was lost/);
    expect(repairResultText({ ...repaired, percent_kept: 99.98 })).toMatch(/99\.9% kept/);
  });
  it('says nothing was saved for a demo with no damage, a failed check or a cancel', () => {
    expect(repairResultText({ verdict: 'not_damaged' })).toMatch(/nothing saved/);
    expect(repairResultText({ verdict: 'refused', reasons: ['3 entity counts disagree'] }))
      .toBe('Not saved: the repaired demo failed a check (3 entity counts disagree).');
    expect(repairResultText({ verdict: 'cancelled' })).toMatch(/Nothing was saved/);
  });
  it('lists the gaps in its tooltip', () => {
    expect(repairGapsTitle(repaired)).toMatch(/^Gaps, in time since the recording started: 0:39/);
    expect(repairGapsTitle({ verdict: 'not_damaged', holes: [] })).toBe('');
  });
});

// Part of #2273: a repair turned away because one of the same demo was
// already running read "Repair failed", though nothing failed.
describe('a repair that threw', () => {
  const running = repairError({ message: 'C:/d/a.dem is already being repaired', already_running: true });
  const failed = repairError({ message: 'C:/d/a.dem: no frames', already_running: false });

  it('says it was not started while another repair of the demo runs', () => {
    const line = 'Not started: a repair of this demo is already running.';
    expect(repairFailedText(running)).toBe(line);
    expect(repairFailedText(running, STRINGS.REPAIR.repairSplitFailed)).toBe(line);
    expect(repairFailedToast('a.dem', running))
      .toEqual({ text: 'a.dem is already being repaired, so this repair was not started.', type: 'info' });
  });

  it('says a repair that failed failed, and why', () => {
    expect(repairFailedText(failed)).toBe('Repair failed: C:/d/a.dem: no frames');
    expect(repairFailedText(failed, STRINGS.REPAIR.repairSplitFailed)).toBe('Repair & Split failed: C:/d/a.dem: no frames');
    expect(repairFailedToast('a.dem', failed)).toEqual({ text: 'Could not repair a.dem: C:/d/a.dem: no frames', type: 'error' });
  });
});
