// A repaired copy beside the whole demo: which one a project keeps (#1590).
import { describe, it, expect } from 'vitest';
import { givesWayToWhole } from './copy_order.js';
import { findCoveredDemos } from './covered_demos.js';
import { findSameHighlights } from './same_highlight.js';
import { demoOf } from './test_fixtures/recording_copies.js';

const leaving = (demos, options) => findCoveredDemos(demos, options).map((p) => p.demo.name);
const keptIn = (demos, from) => findSameHighlights(demos).repeats.get(from.streaks[0])?.keptDemo.name;
// A repair adds frames of its own: ci_fixture.dem with one gap repaired has
// 146,408 frames, and 141,213 before it was damaged.
const repaired = (ks = [1, 2], extra = {}) => demoOf('match_repaired', ks, { playback_frames: 146408, modified_unix_secs: 1, ...extra });
const whole = (ks = [1, 2], extra = {}) => demoOf('from-the-server', ks, { playback_frames: 141213, ...extra });

describe('a repaired copy beside the whole demo', () => {
  it('is the one that leaves, though it has more frames and is older', () => {
    expect(leaving([repaired(), whole()])).toEqual(['match_repaired.dem']);
    const [r, w] = [repaired(), whole()];
    expect(leaving([r, w], { added: new Set([w]) })).toEqual(['match_repaired.dem']);
    expect(leaving([r, w], { added: new Set([r]) })).toEqual(['match_repaired.dem']);
  });

  it('leaves its highlights to the whole one, its marks counting for less', () => {
    const [r, w] = [repaired(), whole()];
    r.streaks[0].curation = 'Keep';
    expect(keptIn([r, w], r)).toBe('from-the-server.dem');
    expect(findSameHighlights([r, w]).answeredElsewhere.get(w.streaks[0])).toMatchObject({ demo: r, curation: 'Keep' });
  });

  it('is told by every name a repair or a split of one gives', () => {
    const w = whole();
    ['match_repaired', 'match_repaired-2', 'match_repaired-1000', 'match_repaired_split1_anzio', 'match_repaired-2_split1_anzio',
      'match_repaired_dod_anzio_1', 'match_repaired (2)', 'Match_Repaired_split1_anzio (2)'].forEach((name) => {
      expect(givesWayToWhole(demoOf(name, [1]), [w]), name).toBe(true);
    });
    ['match', 'match_repaired-1', 'match_repaired-02', 'match_repairedx', 'repaired'].forEach((name) => {
      expect(givesWayToWhole(demoOf(name, [1]), [w]), name).toBe(false);
    });
  });

  it('leaves as a Split Maps piece too, also while the damaged demo it came from is there', () => {
    const damaged = demoOf('match', [1], { signon_maps: ['dod_anzio', 'dod_orange'], playback_frames: 60000, damage: { after_secs: 300, bytes_unread: 5000000 } });
    const piece = demoOf('match_repaired_split1_anzio', [1, 2], { playback_frames: 146408 });
    expect(leaving([piece, whole()])).toEqual(['match_repaired_split1_anzio.dem']);
    expect(leaving([damaged, piece, whole()])).toEqual(['match_repaired_split1_anzio.dem']);
    expect(leaving([damaged, piece])).toEqual([]);
  });

  it('stays when it has a highlight the other lacks, or is much longer', () => {
    expect(leaving([repaired([1, 2, 3]), whole()])).toEqual(['from-the-server.dem']);
    expect(leaving([repaired(), whole([1, 2], { playback_frames: 100000 })])).toEqual(['from-the-server.dem']);
  });

  it('is kept over a copy that is no better: damaged, gone, repaired too, or stopping partway', () => {
    const others = [
      whole([1, 2], { damage: { after_secs: 900, bytes_unread: 20 } }), whole([1, 2], { missing: true }), whole([1, 2], { no_camera_data: true }),
      whole([1, 2], { stall_stop_secs: 500 }), demoOf('other_repaired', [1, 2]),
    ];
    others.forEach((o) => expect(givesWayToWhole(repaired(), [o])).toBe(false));
  });

  it('is kept over the demo it was repaired from, which a scan can read as undamaged', () => {
    const from = demoOf('match', [1, 2], { playback_frames: 141213 });
    expect(givesWayToWhole(repaired(), [from])).toBe(false);
    expect(leaving([from, repaired()])).toEqual(['match.dem']);
  });
});
