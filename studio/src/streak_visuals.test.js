import { describe, it, expect } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { updateStreakVisuals } from './streak_visuals.js';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');

// `CaptureStreak::update_visuals` (native/src/patch/types.rs) is tested on
// the same table, so the label a scan writes and the one an edit rewrites
// can't drift apart (#2173).
const cases = JSON.parse(fs.readFileSync(path.join(repo, 'test-fixtures', 'streak_visuals.json'), 'utf8'));

describe('updateStreakVisuals on the table the Rust side shares', () => {
  it('has cases', () => {
    expect(cases.length).toBeGreaterThan(0);
  });

  for (const c of cases) {
    it(c.case, () => {
      const streak = { kills: c.kills, start_index: c.start_index, end_index: c.end_index };
      updateStreakVisuals(streak);
      expect({
        start_tick: streak.start_tick,
        end_tick: streak.end_tick,
        kill_count: streak.kill_count,
        duration_string: streak.duration_string,
        timeline_string: streak.timeline_string,
      }).toEqual({
        start_tick: c.start_tick,
        end_tick: c.end_tick,
        kill_count: c.kill_count,
        duration_string: c.duration_string,
        timeline_string: c.timeline_string,
      });
    });
  }
});

describe('updateStreakVisuals on a project saved before the range editor', () => {
  it('takes a missing range as the whole highlight', () => {
    const streak = { kills: [[10, 1, 'Garand'], [20, 3, 'Kabar']] };
    updateStreakVisuals(streak);
    expect([streak.start_index, streak.end_index, streak.timeline_string]).toEqual([0, 1, 'Garand, (+0:02) Kabar']);
  });
});
