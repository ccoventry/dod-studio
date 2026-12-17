import { describe, it, expect } from 'vitest';
import { resultsOf, takeLabel, preGameLine } from './batch_results.js';
import { STRINGS } from './strings.js';

const dispatch = (over = {}) => ({
  streaks: [{ target_player: 'm00cat', kill_count: 4, kills: [[100, 61, 'k98']], start_index: 0, end_index: 0 }],
  ...over,
});
const block = (over = {}) => ({ demo_name: 'wsod25_grp5_h1', source_streak_indices: [0], ...over });

describe('takeLabel', () => {
  it('says nothing about gaps for a take recorded at real time', () => {
    expect(takeLabel(block(), dispatch())).not.toContain('gap');
  });

  it('notes a take whose gap between kills was recorded sped up (#831)', () => {
    const d = dispatch({ kill_gaps: { mode: 'fast_forward', over_seconds: 8, speed: 4 } });
    expect(takeLabel(block({ ramped_gaps: 1 }), d)).toMatch(/\(gap at 4x\)$/);
    expect(takeLabel(block({ ramped_gaps: 2 }), d)).toMatch(/\(2 gaps at 4x\)$/);
  });
});

describe('resultsOf', () => {
  it('does not count a rendered take the check also marked not captured as used (#2111)', () => {
    const { rows, totals } = resultsOf({ blocks: [block({ captured: false, rendered: true, clip_verdict: { failed: 'no_stop' } }), block({ captured: true, renderable: false })] }, dispatch());
    expect(rows.map((r) => r.status)).toEqual(['failed', 'unrenderable']);
    expect(totals.captured - totals.renderable).toBe(1);
  });

  it('shows a take rendered and kept as captured (#2111)', () => {
    const { rows } = resultsOf({ blocks: [block({ captured: true, renderable: true, rendered: false })] }, dispatch());
    expect(rows[0].status).toBe('ok');
  });

  it('shows a take rendered and deleted while capturing as rendered, not unrenderable (#2111)', () => {
    const { rows, totals } = resultsOf({ blocks: [block({ captured: true, renderable: false, rendered: true }), block({ captured: true, renderable: false })] }, dispatch());
    expect(rows.map((r) => r.status)).toEqual(['rendered', 'unrenderable']);
    expect(totals.renderable).toBe(1);
  });

  it('shows a take OBS started late as late, with by how much (#1109)', () => {
    const { rows, totals } = resultsOf({ blocks: [block({ captured: true, renderable: true }), block({ started_late_ms: 240 })] }, dispatch());
    expect(rows.map((r) => r.status)).toEqual(['ok', 'late']);
    expect(rows[1].lateMs).toBe(240);
    expect(totals.captured).toBe(1);
  });

  it("shows a clip the game reported failed or short by the game's verdict (#1401)", () => {
    const { rows } = resultsOf({
      blocks: [
        block({ captured: false, clip_verdict: { failed: 'no_start' } }),
        block({ captured: true, renderable: true, clip_verdict: { short: { recorded_secs: 16.75, planned_secs: 16.76, kills_outside: 1 } } }),
        block({ captured: false }),
      ],
    }, dispatch());
    expect(rows.map((r) => r.status)).toEqual(['failed', 'short_plan', 'missing']);
  });

  it('shows a clip a cancelled batch never reached as not reached, not missing (#1434)', () => {
    const { rows } = resultsOf({
      ended_by: 'cancel',
      blocks: [
        block({ captured: true, renderable: true }),
        block({ captured: false }),
        block({ captured: false, not_reached: true }),
      ],
    }, dispatch());
    expect(rows.map((r) => r.status)).toEqual(['ok', 'missing', 'not_reached']);
    expect(rows[2].endedBy).toBe('cancel');
  });

  it("shows a clip whose demo the game skipped with the game's reason, not as missing (#2025)", () => {
    const why = 'the demo stopped playing';
    const { rows } = resultsOf({
      ended_by: 'cancel',
      blocks: [
        block({ captured: true, renderable: true, skipped_by_game: why }),
        block({ captured: false, skipped_by_game: why }),
        block({ captured: false, not_reached: true, skipped_by_game: why }),
      ],
    }, dispatch());
    expect(rows.map((r) => r.status)).toEqual(['ok', 'skipped', 'skipped']);
    expect(rows[1].skippedWhy).toBe(why);
    expect(STRINGS.BATCH_RESULTS.skippedByGame(why)).toContain(why);
  });

  it("shows a direct-to-video take whose FFmpeg never started as no video, with why, not Captured (#2082)", () => {
    const { rows, totals } = resultsOf({
      blocks: [
        block({ captured: true, renderable: true }),
        block({ captured: false, renderable: false, no_video: true, bytes: 900000 }),
      ],
    }, dispatch());
    expect(rows.map((r) => r.status)).toEqual(['ok', 'no_video']);
    expect(totals.captured).toBe(1);
    expect(STRINGS.BATCH_RESULTS.STATUS.no_video).toContain("ffmpeg.ini");
  });

  it("shows an OBS take salvaged after OBS's stop failed as cut off, not Captured (#2066)", () => {
    const { rows, totals } = resultsOf({
      blocks: [
        block({ captured: true, renderable: true }),
        block({ captured: false, renderable: false, obs_salvaged: true, bytes: 900000 }),
      ],
    }, dispatch());
    expect(rows.map((r) => r.status)).toEqual(['ok', 'obs_salvaged']);
    expect(totals.captured).toBe(1);
    expect(STRINGS.BATCH_RESULTS.STATUS.obs_salvaged).toContain("OBS's stop failed at the clip's end");
  });
});

describe('preGameLine (#1899)', () => {
  it('adds the footer line of a cancel that came before the game', () => {
    const line = 'Capture cancelled before the game started. Nothing was captured.';
    expect(preGameLine('cancelled', line)).toBe(line);
  });
  it('adds nothing for an error or no line', () => {
    expect(preGameLine('error', 'no room on D:')).toBe('');
    expect(preGameLine('cancelled', '')).toBe('');
  });
  it('adds nothing when the line only repeats the outcome', () => {
    expect(preGameLine('cancelled', 'Cancelled')).toBe('');
  });
});

describe('outcome full stops (#1899)', () => {
  const S = STRINGS.BATCH_RESULTS;
  it('adds a full stop only when the line lacks one', () => {
    expect(S.outcome('error', 'Close the game.')).toBe('Stopped: Close the game.');
    expect(S.outcome('error', 'no room on D:')).toBe('Stopped: no room on D:.');
    expect(S.outcome('error', '')).toBe('Stopped: see the activity log.');
  });
});
