import { describe, it, expect } from 'vitest';
import { setStatusByHand, restoreStatus, setVerifiedStatus, setCuration, isSkipped, isDemoTracked, isClipInProject, countClips, clipsOf, takenUids, streakUid, markTakesRendered, CURATION } from './take_index.js';
import { applyRescanWork, matchRescanHighlights } from './rescan_carry.js';

/** What a queue rescan does to a demo's work (queue_scan.js). */
function rescanned(previous, fresh) {
  applyRescanWork(previous, matchRescanHighlights(previous, fresh));
  return fresh;
}

const streak = (extra = {}) => ({ player_index: 1, kills: [[100, 1.0, 'K98'], [200, 3.0, 'K98']], ...extra });

describe('a demo with work its last scan had no highlight for (#1972)', () => {
  const demo = () => ({ path: 'a.dem', streaks: [], setAside: [streak({ notes: 'n', status: 'Captured' })] });

  it('is tracked, so Clear Untracked keeps it', () => {
    expect(isDemoTracked(demo())).toBe(true);
    expect(isDemoTracked({ path: 'a.dem', streaks: [] })).toBe(false);
  });

  it('has a finished render marked on that highlight too', () => {
    const d = demo();
    expect(markTakesRendered({ take: [streakUid('a.dem', d.setAside[0])] }, ['take'], [d])).toBe(1);
    expect(d.setAside[0].status).toBe('Rendered');
  });
});

describe('status source (#105)', () => {
  it('a status set by hand carries the mark', () => {
    const s = streak();
    setStatusByHand(s, 'Rendered');
    expect(s.status).toBe('Rendered');
    expect(s.statusByHand).toBe(true);
  });

  it('moves backwards too', () => {
    const s = streak({ status: 'Rendered' });
    setStatusByHand(s, 'Pending');
    expect(s.status).toBe('Pending');
    expect(s.statusByHand).toBe(true);
  });

  it('Undo restores a verified status and drops the mark', () => {
    const s = streak({ status: 'Captured' });
    const previous = setStatusByHand(s, 'None');
    restoreStatus(s, previous);
    expect(s.status).toBe('Captured');
    expect('statusByHand' in s).toBe(false);
  });

  it('Undo restores an earlier hand-set status with its mark', () => {
    const s = streak();
    setStatusByHand(s, 'Pending');
    const previous = setStatusByHand(s, 'Rendered');
    restoreStatus(s, previous);
    expect(s.status).toBe('Pending');
    expect(s.statusByHand).toBe(true);
  });

  it('Undo of the first change leaves the status unset', () => {
    const s = streak();
    restoreStatus(s, setStatusByHand(s, 'Captured'));
    expect('status' in s).toBe(false);
    expect('statusByHand' in s).toBe(false);
  });

  it('a verified capture or render clears the mark', () => {
    const s = streak();
    setStatusByHand(s, 'Captured');
    expect(setVerifiedStatus(s, 'Captured')).toBe(false);
    expect('statusByHand' in s).toBe(false);
    expect(setVerifiedStatus(s, 'Rendered')).toBe(true);
    expect(s.status).toBe('Rendered');
  });

  it('the mark survives a project save/load round trip', () => {
    const demo = { path: 'C:/demos/a.dem', streaks: [streak()] };
    setStatusByHand(demo.streaks[0], 'Rendered');
    const loaded = JSON.parse(JSON.stringify({ demos: [demo] })).demos[0];
    expect(loaded.streaks[0].status).toBe('Rendered');
    expect(loaded.streaks[0].statusByHand).toBe(true);
  });

  it('the mark survives a re-scan', () => {
    const previous = { path: 'C:/demos/a.dem', streaks: [streak()] };
    setStatusByHand(previous.streaks[0], 'Captured');
    const fresh = rescanned(previous, { path: 'C:/demos/a.dem', streaks: [streak()] });
    expect(fresh.streaks[0].status).toBe('Captured');
    expect(fresh.streaks[0].statusByHand).toBe(true);
  });

  it('a re-scan does not invent the mark', () => {
    const previous = { path: 'C:/demos/a.dem', streaks: [streak({ status: 'Captured' })] };
    const fresh = rescanned(previous, { path: 'C:/demos/a.dem', streaks: [streak()] });
    expect('statusByHand' in fresh.streaks[0]).toBe(false);
  });
});

describe('curation (#44)', () => {
  it('Skip unticks and marks the row; clearing it leaves the tick alone', () => {
    const s = streak({ selected: true });
    setCuration(s, CURATION.SKIP);
    expect(isSkipped(s)).toBe(true);
    expect(s.selected).toBe(false);
    setCuration(s, '');
    expect(s.curation).toBeUndefined();
    expect(isSkipped(s)).toBe(false);
  });

  it('Keep does not change the tick, and any mark counts as tracked', () => {
    const s = streak({ selected: true });
    setCuration(s, CURATION.KEEP);
    expect(s.selected).toBe(true);
    expect(isDemoTracked({ streaks: [s] })).toBe(true);
  });

  it('Maybe keeps the row tickable and counts as tracked (#661)', () => {
    const s = streak({ selected: true });
    setCuration(s, CURATION.MAYBE);
    expect(s.curation).toBe('Maybe');
    expect(s.selected).toBe(true);
    expect(isSkipped(s)).toBe(false);
    expect(isDemoTracked({ streaks: [s] })).toBe(true);
  });

  it('survives a re-scan', () => {
    const before = { path: 'd.dem', streaks: [streak({ curation: CURATION.SKIP })] };
    const after = rescanned(before, { path: 'd.dem', streaks: [streak()] });
    expect(after.streaks[0].curation).toBe(CURATION.SKIP);
  });
});

describe('markBlockCaptured', () => {
  it('marks the highlights a block covers Captured and records the take for its render', async () => {
    const { markBlockCaptured, resolveTake, streakUid } = await import('./take_index.js');
    const { HIGHLIGHT_STATUS } = await import('./status_colors.js');
    const a = streak({ status: HIGHLIGHT_STATUS.PENDING });
    const b = streak({ player_index: 2, status: HIGHLIGHT_STATUS.RENDERED });
    const dispatch = { streaks: [a, b], demoPaths: ['d1.dem', 'd1.dem'] };
    const takeIndex = {};
    const marked = markBlockCaptured({ take_key: 's/b0', source_streak_indices: [0, 1] }, dispatch, takeIndex);
    expect(a.status).toBe(HIGHLIGHT_STATUS.CAPTURED);
    // Status only moves forward: a verified Rendered stays.
    expect(b.status).toBe(HIGHLIGHT_STATUS.RENDERED);
    expect(marked).toEqual({ advanced: 1, markCleared: false });
    expect(resolveTake(takeIndex, 's/b0')).toEqual([streakUid('d1.dem', a), streakUid('d1.dem', b)]);
    // Seen again at the batch's end (#861 marks it first): nothing changes.
    expect(markBlockCaptured({ take_key: 's/b0', source_streak_indices: [0, 1] }, dispatch, takeIndex))
      .toEqual({ advanced: 0, markCleared: false });
  });
});

it('countClips adds up the clips of every demo, one captured through the take index included', () => {
  const row = (start_tick, extra) => ({ kills: [], start_tick, end_tick: start_tick + 1, player_index: 1, ...extra });
  const taken = row(5);
  const demos = [
    { path: 'a.dem', streaks: [row(1, { curation: CURATION.KEEP }), row(3), taken] },
    { path: 'b.dem', streaks: [row(1, { curation: CURATION.SKIP })] },
    { path: 'c.dem' },
  ];
  expect(countClips(demos, { take0000: [streakUid('a.dem', taken)] })).toBe(2);
  expect(countClips(demos, null)).toBe(1);
  expect(clipsOf(demos[0], takenUids({ take0000: [streakUid('a.dem', taken)] }))).toEqual([demos[0].streaks[0], taken]);
  expect(clipsOf(demos[2], takenUids(null))).toEqual([]);
  expect(countClips(null, null)).toBe(0);
});

describe('isClipInProject', () => {
  const untouched = { player_index: 1, kills: [[10], [20]], start_index: 0, end_index: 1 };

  it('counts a marked row and leaves out an untouched one', () => {
    expect(isClipInProject('a.dem', { ...untouched, curation: CURATION.KEEP }, new Set())).toBe(true);
    expect(isClipInProject('a.dem', { ...untouched }, new Set())).toBe(false);
  });

  it('counts a row with a take, even with nothing else on it', () => {
    const row = { ...untouched };
    expect(isClipInProject('a.dem', row, new Set([streakUid('a.dem', row)]))).toBe(true);
  });

  it('leaves out a Skip, whatever else it holds', () => {
    expect(isClipInProject('a.dem', { ...untouched, curation: CURATION.SKIP, status: 'Captured' }, new Set())).toBe(false);
  });
});
