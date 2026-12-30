import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));

import { createQueueSameHighlights } from './queue_same_highlights.js';
import { buildReviewQueue, dropRepeats, REVIEW_COVERS } from './review_queue.js';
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

// The lookups are checked once per turn of the event loop; a change made
// between two asks in one test waits for the next turn.
const nextTurn = () => new Promise((resolve) => { setTimeout(resolve, 0); });

function setUp(demos = queue()) {
  const log = vi.fn();
  const same = createQueueSameHighlights({ getDemos: () => demos, log, now: () => 0 });
  return { demos, log, same };
}

describe('createQueueSameHighlights', () => {
  it('names the piece\'s highlight for each of the original\'s', () => {
    const { demos, same } = setUp();
    const r = same.repeatOf(demos[0].streaks[1]);
    expect(r.keptDemo).toBe(demos[1]);
    expect(r.number).toBe(2);
    expect(same.repeatOf(demos[1].streaks[1])).toBeNull();
  });

  it('works the answer out again once a demo leaves the queue', async () => {
    const { demos, same } = setUp();
    expect(same.repeatOf(demos[0].streaks[0])).not.toBeNull();
    demos.pop();
    await nextTurn();
    expect(same.repeatOf(demos[0].streaks[0])).toBeNull();
  });

  it('works the answer out again for another list in the same turn', () => {
    let demos = queue();
    const same = createQueueSameHighlights({ getDemos: () => demos, log: vi.fn(), now: () => 0 });
    expect(same.repeatOf(demos[0].streaks[0])).not.toBeNull();
    demos = demos.slice(0, 1);
    expect(same.repeatOf(demos[0].streaks[0])).toBeNull();
  });

  it('works the answer out again when a rescan replaces a demo\'s highlights', async () => {
    const { demos, same } = setUp();
    const old = demos[0].streaks[0];
    expect(same.repeatOf(old)).not.toBeNull();
    demos[0].streaks = [highlight(70), highlight(400)];
    await nextTurn();
    expect(same.repeatOf(demos[0].streaks[0])).not.toBeNull();
  });

  it('names each repeat\'s kept highlight for Review, leaving a repeat ticked by hand in', () => {
    const { demos, same } = setUp();
    demos[0].streaks[0].selected = true;
    const skips = same.reviewSkips();
    expect(skips.has(streakUid(demos[0].path, demos[0].streaks[0]))).toBe(false);
    expect(skips.get(streakUid(demos[0].path, demos[0].streaks[1]))).toBe(streakUid(demos[1].path, demos[1].streaks[1]));
    expect(skips.size).toBe(1);
  });

  it('never writes onto a highlight, so nothing marks the project unsaved', () => {
    const { demos, same } = setUp();
    demos[0].streaks[0].curation = 'Keep';
    demos[0].streaks[0].notes = 'flick';
    const before = JSON.stringify(demos);
    same.logChanges();
    same.repeatOf(demos[0].streaks[0]);
    same.reviewSkips();
    expect(JSON.stringify(demos)).toBe(before);
    expect(same.answeredElsewhereOf(demos[1].streaks[0])).toMatchObject({ curation: 'Keep', notes: 'flick' });
  });

  it('flags both copies answered differently and leaves neither out', () => {
    const { demos, same } = setUp();
    demos[0].streaks[0].curation = 'Keep';
    demos[1].streaks[0].curation = 'Skip';
    expect(same.repeatOf(demos[0].streaks[0])).toBeNull();
    expect(same.conflictOf(demos[0].streaks[0]).otherDemo).toBe(demos[1]);
    expect(same.conflictOf(demos[1].streaks[0]).otherDemo).toBe(demos[0]);
  });

  it('works the copies out again once an answer changes in place', async () => {
    const { demos, same } = setUp();
    expect(same.repeatOf(demos[0].streaks[0])).not.toBeNull();
    demos[0].streaks[0].curation = 'Keep';
    demos[1].streaks[0].curation = 'Skip';
    await nextTurn();
    expect(same.repeatOf(demos[0].streaks[0])).toBeNull();
    expect(same.conflictOf(demos[0].streaks[0])).not.toBeNull();
  });

  it('logs what it found once per change of the queue', async () => {
    const { demos, same, log } = setUp();
    same.logChanges();
    await nextTurn();
    same.logChanges();
    expect(log).toHaveBeenCalledTimes(1);
    expect(log.mock.calls[0][0]).toContain('2 highlights in 1 demo');
    demos.pop();
    await nextTurn();
    same.logChanges();
    expect(log).toHaveBeenCalledTimes(2);
    expect(log.mock.calls[1][0]).toContain('0 highlights');
  });

  it('logs nothing for a queue with no repeats', () => {
    const { same, log } = setUp([demo('C:\\a.dem', ['dod_anzio'])]);
    same.logChanges();
    expect(log).not.toHaveBeenCalled();
  });
});

describe('dropRepeats', () => {
  // A review the way review_mode.js builds one: Review's box reads marks
  // through markOf, and repeats go only when their kept highlight is listed.
  const reviewOf = (demos, same, paths, covers = REVIEW_COVERS.ALL) => dropRepeats(
    buildReviewQueue(demos, paths, covers, null, { markOf: same.markOf }),
    same.reviewSkips(),
  );
  const keyOf = (demo, i) => streakUid(demo.path, demo.streaks[i]);

  it('takes the repeats out of a review that plays their kept highlight, and counts them', () => {
    const demos = queue();
    const { same } = setUp(demos);
    const { highlights, repeats } = reviewOf(demos, same, demos.map((d) => d.path));
    expect(repeats).toBe(2);
    expect(highlights.map((h) => h.demo)).toEqual([demos[1].path, demos[1].path]);
  });

  it('plays a repeat whose kept copy is not in the review', () => {
    const demos = queue();
    const { same } = setUp(demos);
    const { highlights, repeats } = reviewOf(demos, same, [demos[0].path]);
    expect(repeats).toBe(0);
    expect(highlights).toHaveLength(2);
  });

  // The re-review's shapes: the answer sits only on the repeat (the
  // original); the kept piece row is unmarked but shows it.
  [['Keep', REVIEW_COVERS.KEEP], ['Maybe', REVIEW_COVERS.MAYBE], ['Skip', REVIEW_COVERS.SKIP]].forEach(([mark, covers]) => {
    it(`a ${mark} review plays an answer shown from the other copy once, never dropping it`, () => {
      const demos = queue();
      demos[0].streaks[0].curation = mark;
      const { same } = setUp(demos);
      const { highlights, repeats } = reviewOf(demos, same, demos.map((d) => d.path), covers);
      // The kept piece row counts as answered `mark`, so it plays; the repeat goes.
      expect(highlights.map((h) => h.key)).toEqual([keyOf(demos[1], 0)]);
      expect(repeats).toBe(1);
    });

    it(`a ${mark} review that lists no kept highlight drops nothing`, () => {
      const demos = queue();
      demos[0].streaks[0].curation = mark;
      demos[1].streaks[0].curation = mark;
      const { same } = setUp(demos);
      const built = buildReviewQueue(demos, demos.map((d) => d.path), covers, null, { markOf: () => undefined });
      // Nothing is listed, so nothing can be dropped with nothing in its place.
      expect(dropRepeats(built, same.reviewSkips()).repeats).toBe(0);
    });
  });

  it('an Unmarked review doesn\'t ask again a kept highlight answered on its other copy', () => {
    const demos = queue();
    demos[0].streaks[0].curation = 'Skip';
    const { same } = setUp(demos);
    const { highlights } = reviewOf(demos, same, demos.map((d) => d.path), REVIEW_COVERS.UNMARKED);
    expect(highlights.map((h) => h.key)).toEqual([keyOf(demos[1], 1)]);
    expect(demos[1].streaks[0].curation).toBeUndefined();
  });

  it('an Unmarked review asks a kept highlight its two other copies answered differently (#1590)', () => {
    const demos = [...queue(), demo('D:\\stick\\m.dem', ['dod_tensions', 'dod_orange'])];
    demos[0].streaks[0].curation = 'Skip';
    demos[2].streaks[0].curation = 'Keep';
    const { same, log } = setUp(demos);
    expect(same.markOf(demos[1].streaks[0])).toBeUndefined();
    const paths = demos.map((d) => d.path);
    expect(reviewOf(demos, same, paths, REVIEW_COVERS.UNMARKED).highlights.map((h) => h.key)).toContain(keyOf(demos[1], 0));
    expect(reviewOf(demos, same, paths).highlights.map((h) => h.key)).toEqual([keyOf(demos[1], 0), keyOf(demos[1], 1)]);
    same.logChanges();
    expect(log.mock.calls[0][0]).toContain('; 1 counted as unanswered, its other copies marked differently (0 ms)');
  });

  it('plays a repeat whose kept highlight the review can\'t play, though its demo is in the review', () => {
    const demos = queue();
    // The piece's first highlight needs a rescan (no demo-player times), so
    // the review skips it; its second still plays, so the demo is in the list.
    delete demos[1].streaks[0].viewdemo_times;
    const { same } = setUp(demos);
    const { highlights } = reviewOf(demos, same, demos.map((d) => d.path));
    expect(highlights.map((h) => h.key)).toContain(keyOf(demos[0], 0));
    expect(highlights.map((h) => h.key)).not.toContain(keyOf(demos[0], 1));
  });

  it('a repeat left out of a review always has its kept highlight in the list', () => {
    const demos = queue();
    demos[0].streaks[0].curation = 'Keep';
    demos[0].streaks[1].curation = 'Maybe';
    const { same } = setUp(demos);
    Object.values(REVIEW_COVERS).forEach((covers) => {
      const built = buildReviewQueue(demos, demos.map((d) => d.path), covers, null, { markOf: same.markOf });
      const kept = dropRepeats(built, same.reviewSkips()).highlights.map((h) => h.key);
      const dropped = built.highlights.filter((h) => !kept.includes(h.key));
      dropped.forEach((h) => expect(kept).toContain(same.reviewSkips().get(h.key)));
    });
  });
});
