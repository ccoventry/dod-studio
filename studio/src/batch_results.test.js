import { afterEach, describe, it, expect, vi } from 'vitest';
import { batchCaughtUp, batchEnded, batchStarted, lastBatch, onLastBatch, resultsOf, takeLabel, preGameLine, deletedTakeKeys, rowAfterDelete, withDeletedTakes } from './batch_results.js';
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

  it('shows an OBS take recorded across a freeze as captured, with the freeze, ahead of a short warning (#2388)', () => {
    const short = { short: { recorded_secs: 15, planned_secs: 16, kills_outside: 0 } };
    const { rows, totals } = resultsOf({
      blocks: [
        block({ captured: true, renderable: true, freeze_secs: [] }),
        block({ captured: true, renderable: true, freeze_secs: [40.2], clip_verdict: short }),
        block({ captured: false, cut_short: true, freeze_secs: [] }),
      ],
    }, dispatch());
    expect(rows.map((r) => r.status)).toEqual(['ok', 'frozen', 'cut_short']);
    expect(rows.map((r) => r.freezeSecs)).toEqual([null, [40.2], null]);
    expect(totals.captured).toBe(2);
    expect(totals.renderable).toBe(2);
  });

  it("counts no take on disk for a frozen or short clip Render While Capturing rendered and deleted (#2406's review, finding 3)", () => {
    const short = { short: { recorded_secs: 15, planned_secs: 16, kills_outside: 0 } };
    const { rows, totals } = resultsOf({
      blocks: [
        block({ captured: true, renderable: true, rendered: true, bytes: 4096, freeze_secs: [40] }),
        block({ captured: true, renderable: true, rendered: true, bytes: 4096, clip_verdict: short }),
        block({ captured: true, renderable: true, bytes: 100, freeze_secs: [40] }),
      ],
    }, dispatch());
    expect(rows.map((r) => r.status)).toEqual(['frozen', 'short_plan', 'frozen']);
    expect(totals.onDisk).toBe(1);
    expect(totals.bytes).toBe(100);
    expect(totals.renderable).toBe(3);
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

  // #2020's step 47: clip 1 was rendered and its take deleted before the
  // take check looked, which reads it captured, not renderable, rendered.
  it("shows a take rendered and deleted while capturing as rendered, not \"can't render yet\"", () => {
    const { rows, totals } = resultsOf({
      blocks: [
        block({ captured: true, renderable: false, rendered: true, bytes: 0 }),
        block({ captured: false, cut_short: true, short_take: { cause: 'cut_off', video_secs: 0, audio_secs: 1.53 } }),
      ],
    }, dispatch());
    expect(rows.map((r) => r.status)).toEqual(['rendered', 'short']);
    expect(STRINGS.BATCH_RESULTS.STATUS.rendered).toBe('Captured and rendered');
    expect(totals.captured - totals.renderable).toBe(0);
    expect(STRINGS.BATCH_RESULTS.totals(totals.captured, totals.takes, '0 MB', totals.captured - totals.renderable))
      .not.toContain("can't use");
  });

  it("still says can't render yet for a captured take Render Studio doesn't admit", () => {
    const { rows, totals } = resultsOf({ blocks: [block({ captured: true, renderable: false })] }, dispatch());
    expect(rows[0].status).toBe('unrenderable');
    expect(totals.captured - totals.renderable).toBe(1);
  });

  // #2020 round 8: a rendered take the game then reported failed is not
  // captured, so it is not one Render Studio can't use either.
  it('never counts a rendered take that is not captured as one Render Studio can use', () => {
    const { totals } = resultsOf({
      blocks: [block({ captured: false, rendered: true, clip_verdict: { failed: 'no_stop' } })],
    }, dispatch());
    expect(totals.captured - totals.renderable).toBe(0);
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

// #2014: a partial take's row says why, not "Video stops
// early: 3.0 s of 3.0 s" for a take whose lengths agree.
describe('partial take rows (#1105, #2014)', () => {
  const S = STRINGS.BATCH_RESULTS;
  const short = (cause, video = 3, audio = 3) => block({
    captured: false, cut_short: true, short_take: { cause, video_secs: video, audio_secs: audio },
  });

  it('keeps the take its files show partial, with its cause', () => {
    const { rows } = resultsOf({ blocks: [short('drive_went')] }, dispatch());
    expect(rows[0].status).toBe('short');
    expect(rows[0].short.cause).toBe('drive_went');
  });

  it('says a take whose capture drive went away', () => {
    expect(S.partialTake(short('drive_went').short_take)).toBe('Capture drive went away before the take was finished (partial take, not captured)');
  });

  it('says a take cut off mid-recording', () => {
    expect(S.partialTake(short('cut_off').short_take)).toBe('Cut off mid-recording: its sound file was never finished (partial take, not captured)');
  });

  it('says a take with no frames has none, not 0.0 s of 0.0 s', () => {
    expect(S.partialTake(short('no_frames', 0, null).short_take)).toBe('No video frames (partial take, not captured)');
  });

  it('shows a video that stops early against its audio, also without a cause', () => {
    expect(S.partialTake(short('stopped_early', 1.83, 10.04).short_take)).toBe('Video stops early: 1.8 s of 10.0 s (partial take, not captured)');
    expect(S.partialTake({ video_secs: 1.83, audio_secs: 10.04 })).toBe('Video stops early: 1.8 s of 10.0 s (partial take, not captured)');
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

describe('takes Studio deleted since the check (#2272)', () => {
  const checked = () => resultsOf({
    blocks: [
      block({ captured: true, renderable: true, bytes: 100, take_folder: 'D:\\cap\\s1\\b0' }),
      block({ captured: true, renderable: false, bytes: 50, take_folder: 'D:\\cap\\s1\\b1' }),
      block({ captured: true, renderable: true, bytes: 25, take_folder: 'D:\\cap\\s1\\b2' }),
    ],
  }, dispatch());

  it('answers to the take folder and its block folder, in either spelling', () => {
    const keys = deletedTakeKeys([{ take_folder: 'D:\\Cap\\s1\\b0\\take0000', block_folder: 'D:\\Cap\\s1\\b0', rendered: true }]);
    expect([...keys]).toEqual([['d:/cap/s1/b0/take0000', true], ['d:/cap/s1/b0', true]]);
  });

  it('shows a take deleted after its render as captured and rendered', () => {
    const row = rowAfterDelete({ status: 'ok', captured: true, usable: true, bytes: 100 }, true);
    expect(row).toMatchObject({ status: 'rendered', captured: true, usable: true, deleted: true });
  });

  it('shows a take deleted before any render as captured, take deleted since, and no longer on disk', () => {
    const row = rowAfterDelete({ status: 'unrenderable', captured: true, usable: false, bytes: 50 }, false);
    expect(row).toMatchObject({ status: 'deleted', captured: false, usable: false, deleted: true });
  });

  it("keeps a short clip's warning when its rendered take goes", () => {
    expect(rowAfterDelete({ status: 'short_plan', captured: true, usable: true }, true).status).toBe('short_plan');
  });

  it("keeps a frozen clip's warning when its rendered take goes, and drops it when an unrendered one does (#2388)", () => {
    expect(rowAfterDelete({ status: 'frozen', captured: true, usable: true }, true).status).toBe('frozen');
    expect(rowAfterDelete({ status: 'frozen', captured: true, usable: true }, false).status).toBe('deleted');
  });

  it('keeps the status of a row that held no captured take', () => {
    expect(rowAfterDelete({ status: 'cut_short', captured: false, usable: false }, false))
      .toMatchObject({ status: 'cut_short', deleted: true });
  });

  it("marks only the rows whose takes went and counts their bytes off the totals", () => {
    const deleted = deletedTakeKeys([
      { take_folder: 'D:/cap/s1/b0/take0000', block_folder: 'd:/cap/s1/b0', rendered: true },
      { take_folder: 'D:/cap/s1/b1', block_folder: 'D:/cap/s1/b1', rendered: false },
    ]);
    const { results, changed } = withDeletedTakes(checked(), deleted);
    expect(changed).toBe(2);
    expect(results.rows.map((r) => r.status)).toEqual(['rendered', 'deleted', 'ok']);
    expect(results.totals).toEqual({ takes: 3, captured: 2, onDisk: 1, renderable: 2, bytes: 25 });
  });

  it('changes nothing twice, nor a take the check already found rendered and deleted (#2111)', () => {
    const deleted = deletedTakeKeys([{ take_folder: 'D:/cap/s1/b0', rendered: false }]);
    const once = withDeletedTakes(checked(), deleted).results;
    expect(withDeletedTakes(once, deleted).changed).toBe(0);
    const rwc = resultsOf({ blocks: [block({ captured: true, rendered: true, take_folder: 'D:/cap/s1/b0' })] }, dispatch());
    expect(withDeletedTakes(rwc, deleted).changed).toBe(0);
  });

  it('counts no take of a fully rendered batch Studio deleted as on disk', () => {
    const deleted = deletedTakeKeys(['b0', 'b1', 'b2'].map((b) => ({ take_folder: `D:/cap/s1/${b}`, rendered: true })));
    const { results } = withDeletedTakes(checked(), deleted);
    expect(results.totals).toMatchObject({ takes: 3, onDisk: 0, bytes: 0 });
    const rwc = resultsOf({ blocks: [block({ captured: true, rendered: true, bytes: 2048, take_folder: 'D:/cap/s1/b0' })] }, dispatch());
    expect(rwc.totals).toMatchObject({ onDisk: 0, bytes: 0 });
  });

  it('reads a take Studio deleted before the check, which the check found missing, as deleted or rendered', () => {
    const missing = resultsOf({ blocks: [block({ captured: false, take_folder: 'D:/cap/s1/b0' })] }, dispatch());
    const unrendered = withDeletedTakes(missing, deletedTakeKeys([{ take_folder: 'D:/cap/s1/b0', rendered: false }]));
    expect(unrendered.changed).toBe(1);
    expect(unrendered.results.rows[0]).toMatchObject({ status: 'deleted', deleted: true });
    const rendered = withDeletedTakes(missing, deletedTakeKeys([{ take_folder: 'D:/cap/s1/b0', rendered: true }]));
    expect(rendered.results.rows[0]).toMatchObject({ status: 'rendered', usable: true });
  });

  it('counts no row a delete cannot change, such as one the batch never reached', () => {
    const notReached = resultsOf({ blocks: [block({ not_reached: true, take_folder: 'D:/cap/s1/b0' })] }, dispatch());
    const { results, changed } = withDeletedTakes(notReached, deletedTakeKeys([{ take_folder: 'D:/cap/s1/b0' }]));
    expect(changed).toBe(0);
    expect(results.rows[0]).toMatchObject({ status: 'not_reached', deleted: false });
  });

  it('leaves the rows alone when no deleted take is theirs', () => {
    const { results, changed } = withDeletedTakes(checked(), deletedTakeKeys([{ take_folder: 'D:/cap/s2/b0' }]));
    expect(changed).toBe(0);
    expect(results.totals.bytes).toBe(175);
  });
});

describe('a batch that ran while Studio was closed', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('is the last batch, whose takes its own record of the highlights names', () => {
    vi.stubGlobal('document', { querySelector: () => null });
    const heard = vi.fn();
    onLastBatch(heard);
    batchCaughtUp({
      streak_uids: ['a', 'b', 'c'],
      blocks: [
        block({ source_streak_indices: [0, 1], captured: true, renderable: true, take_folder: 'D:/cap/s1/b0' }),
        block({ source_streak_indices: [2], cut_short: true, cut_by: 'game_closed', take_folder: 'D:/cap/s1/b1' }),
      ],
    }, []);
    expect(heard).toHaveBeenCalledTimes(1);
    const last = lastBatch();
    expect(last).toMatchObject({ kind: 'unwatched', outcome: 'Ran while Studio was closed.', noTakeCheck: false, line: '', obsLine: '' });
    expect(last.rows.map(({ uids, status, captured }) => ({ uids, status, captured }))).toEqual([
      { uids: ['a', 'b'], status: 'ok', captured: true },
      { uids: ['c'], status: 'cut_short', captured: false },
    ]);
    expect(last.rows[1].text).toContain('the game closed');
  });

  // The Clips page's rows and the Last Batch panel read the same words.
  it('says why a take its own files show partial is (#2014)', () => {
    vi.stubGlobal('document', { querySelector: () => null });
    const partial = (cause, i) => block({
      source_streak_indices: [i], captured: false, cut_short: true, take_folder: `D:/cap/s1/b${i}`,
      short_take: { cause, video_secs: 1.83, audio_secs: 10.04 },
    });
    batchCaughtUp({ streak_uids: ['a', 'b', 'c'], blocks: ['cut_off', 'drive_went', undefined].map(partial) }, []);
    expect(lastBatch().rows.map(({ text }) => text)).toEqual([
      'Cut off mid-recording: its sound file was never finished (partial take, not captured)',
      'Capture drive went away before the take was finished (partial take, not captured)',
      'Video stops early: 1.8 s of 10.0 s (partial take, not captured)',
    ]);
  });

  it('says where a setting is as the look that shows does', () => {
    vi.stubGlobal('document', { querySelector: () => null, documentElement: { classList: { contains: () => true } } });
    batchStarted();
    batchEnded('error', 'Change the list in Configuration → Destinations.');
    expect(lastBatch().outcome).toContain('in Settings, under Where files go');
  });

  it("never takes the place of this Studio's own, running or ended", () => {
    vi.stubGlobal('document', { querySelector: () => null });
    const caught = { streak_uids: ['a'], blocks: [block({ captured: true })] };
    batchStarted();
    batchCaughtUp(caught, []);
    expect(lastBatch()).toBe(null);
    batchEnded('completed', '');
    batchCaughtUp(caught, []);
    expect(lastBatch().kind).toBe('completed');
  });
});

describe('recordedAcrossFreeze (#2388)', () => {
  const text = STRINGS.BATCH_RESULTS.recordedAcrossFreeze;

  it("says one freeze's rough length in whole seconds, after the word (#2406's review, findings 2 and 4)", () => {
    expect(text([40.4])).toBe('Captured, but recorded across a freeze of about 40 s: the video holds a still picture for that time');
    expect(text([80.2])).toBe('Captured, but recorded across a freeze of about 80 s: the video holds a still picture for that time');
  });

  it('counts several freezes and adds up their lengths', () => {
    expect(text([25.4, 30.4])).toBe('Captured, but recorded across 2 freezes, about 56 s in all: the video holds a still picture for that time');
  });
});
