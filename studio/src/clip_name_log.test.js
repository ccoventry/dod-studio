import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));

import { clipNamesForTakes, logClipNameReport } from './clip_name_log.js';
import { streakUid } from './take_index.js';

function takeWith(player) {
  const streak = {
    target_player: player, start_tick: 1000, end_tick: 1600, kill_count: 1,
    kills: [[1000, 754.2, 'Garand']], viewdemo_times: [754.2], start_index: 0, end_index: 0,
  };
  return { streak, demo: { path: `C:/d/${player.length}.dem`, name: 'a.dem', streaks: [streak] } };
}

describe('clip name log (#1739)', () => {
  it('logs one counted line for a batch, not one per clip', () => {
    const lines = [];
    const log = (line) => lines.push(line);
    const a = takeWith('\uff2b\uff32\uff2f\uff24');
    const b = takeWith('\uff29\uff23\uff39 2');
    const c = takeWith('plain');
    const d = takeWith('\u2026');
    const demos = [a, b, c, d].map((t) => t.demo);
    const takeIndex = Object.fromEntries([a, b, c, d].map((t, i) => [`s/t${i}`, [streakUid(t.demo.path, t.streak)]]));
    clipNamesForTakes(takeIndex, demos, '{full_name}', {}, log);
    expect(lines).toHaveLength(2);
    expect(lines[0]).toContain('2 of 4');
    expect(lines[1]).toContain('1 had a name made of nothing');
  });

  it('logs nothing when no name changed', () => {
    const lines = [];
    logClipNameReport({ total: 5, folded: 0, fellBack: 0 }, (l) => lines.push(l));
    expect(lines).toEqual([]);
  });
});
