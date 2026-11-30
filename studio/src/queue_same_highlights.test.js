import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));

import { createQueueSameHighlights } from './queue_same_highlights.js';
import { buildReviewQueue, dropRepeats } from './review_queue.js';
import { streakUid } from './take_index.js';

const RECORDER = '76561197972576011';
const highlight = (secs) => ({
  steam_id: RECORDER, player_index: 4, target_player: 'm00cat',
  kills: [[secs * 100, secs, 'K98'], [secs * 100 + 300, secs + 3, 'K98'], [secs * 100 + 600, secs + 6, 'K98']],
  victims: ['a', 'b', 'c'], viewdemo_times: [secs + 50, secs + 53, secs + 56], kill_count: 3,
});
const demo = (path, maps, extra = {}) => ({
  path, is_pov: true, recorder_id: RECORDER, map_name: maps[0], signon_maps: maps,
  streaks: [highlight(70), highlight(400)], ...extra,
});
const queue = () => [
  demo('C:\\POST\\dod\\m.dem', ['dod_tensions', 'dod_orange']),
  demo('C:\\stock\\dod\\m_split1_tensions.dem', ['dod_tensions']),
];

function setUp(demos = queue()) {
  const log = vi.fn();
  const onCarried = vi.fn();
  const same = createQueueSameHighlights({ getDemos: () => demos, log, onCarried, now: () => 0 });
  return { demos, log, onCarried, same };
}

describe('createQueueSameHighlights', () => {
  it('names the piece\'s highlight for each of the original\'s', () => {
    const { demos, same } = setUp();
    const r = same.repeatOf(demos[0].streaks[1]);
    expect(r.keptDemo).toBe(demos[1]);
    expect(r.number).toBe(2);
    expect(same.repeatOf(demos[1].streaks[1])).toBeNull();
  });

  it('works the answer out again once a demo leaves the queue', () => {
    const { demos, same } = setUp();
    expect(same.repeatOf(demos[0].streaks[0])).not.toBeNull();
    demos.pop();
    expect(same.repeatOf(demos[0].streaks[0])).toBeNull();
  });

  it('works the answer out again when a rescan replaces a demo\'s highlights', () => {
    const { demos, same } = setUp();
    const old = demos[0].streaks[0];
    expect(same.repeatOf(old)).not.toBeNull();
    demos[0].streaks = [highlight(70), highlight(400)];
    expect(same.repeatOf(demos[0].streaks[0])).not.toBeNull();
  });

  it('leaves a repeat ticked by hand in the review and the others out', () => {
    const { demos, same } = setUp();
    demos[0].streaks[0].selected = true;
    const keys = same.reviewSkipKeys();
    expect(keys.has(streakUid(demos[0].path, demos[0].streaks[0]))).toBe(false);
    expect(keys.has(streakUid(demos[0].path, demos[0].streaks[1]))).toBe(true);
    expect(keys.size).toBe(1);
  });

  it('carries the original\'s mark onto the piece once and says so', () => {
    const { demos, same, onCarried, log } = setUp();
    demos[0].streaks[0].curation = 'Keep';
    expect(same.applyNewRepeats()).toBe(1);
    expect(demos[1].streaks[0].curation).toBe('Keep');
    expect(onCarried).toHaveBeenCalledTimes(1);
    // The user clears the piece's mark: it isn't put back.
    delete demos[1].streaks[0].curation;
    expect(same.applyNewRepeats()).toBe(0);
    expect(demos[1].streaks[0].curation).toBeUndefined();
    expect(log.mock.calls.filter(([line]) => line.includes('carried'))).toHaveLength(1);
  });

  it('logs what it found once per change of the queue', () => {
    const { demos, same, log } = setUp();
    same.applyNewRepeats();
    same.applyNewRepeats();
    expect(log).toHaveBeenCalledTimes(1);
    expect(log.mock.calls[0][0]).toContain('2 highlights in 1 demo');
    demos.pop();
    same.applyNewRepeats();
    expect(log).toHaveBeenCalledTimes(2);
    expect(log.mock.calls[1][0]).toContain('0 highlights');
  });

  it('logs nothing for a queue with no repeats', () => {
    const { same, log } = setUp([demo('C:\\a.dem', ['dod_anzio'])]);
    same.applyNewRepeats();
    expect(log).not.toHaveBeenCalled();
  });
});

describe('dropRepeats', () => {
  it('takes the repeats out of a review and counts them', () => {
    const demos = queue();
    const same = createQueueSameHighlights({ getDemos: () => demos, log: () => {} });
    const built = buildReviewQueue(demos, demos.map((d) => d.path));
    expect(built.highlights).toHaveLength(4);
    const { highlights, repeats } = dropRepeats(built, same.reviewSkipKeys());
    expect(repeats).toBe(2);
    expect(highlights.map((h) => h.demo)).toEqual([demos[1].path, demos[1].path]);
  });
});
