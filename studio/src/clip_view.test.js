import { describe, it, expect } from 'vitest';
import { CLIP_ACTION, clipView } from './clip_view.js';
import { SPOT } from './clip_batch.js';
import { jobsByTake } from './clips_page_logic.js';
import { recordTake } from './take_index.js';
import { formatWhen } from './render_history.js';
import { STRINGS } from './strings.js';

const S = STRINGS.CLIPS_PAGE;
const AT = new Date(2026, 11, 3, 14, 5).getTime();

/** The row of one captured clip, with `streak`'s fields and the render list's `jobs`. */
function view(streak = {}, jobs = [], { take = true, warningOf = () => null, running = true, starting = false, startingKey = 's/take0015', keys = ['s/take0015'], mode = 'obs', at = AT, folder = 'D:/take0015', spot = null, trouble = null } = {}) {
  const takeIndex = {};
  if (take) recordTake(takeIndex, 's/take0015', ['u'], { captured_at: at, capture_mode: mode, ...(folder ? { take_folder: folder } : {}) });
  const clip = {
    demo: { path: 'd', name: 'd.dem' }, keys: take ? keys : [], name: 'flash_4k', player: 'Ace', mapName: 'dod_flash', time: '3:20',
    streak: { kill_count: 4, status: 'Captured', ...streak },
  };
  return clipView(clip, {
    takeIndex, warningOf, running, spot, trouble, isStarting: (key) => (starting || startingKey !== 's/take0015') && key === startingKey,
    byTake: jobsByTake(jobs.map((job) => ({ take_key: 's/take0015', take_folder: 'D:/take0015', ...job }))),
  });
}

describe("a clip's row", () => {
  it('names the clip, who it is of, its map, its time and a Maybe', () => {
    expect(view().about).toBe('Ace · dod_flash · 3:20');
    expect(view({ curation: 'Maybe' }).about).toBe('Ace · dod_flash · 3:20 · Maybe');
    expect(view({ notes: ' nice ' }).note).toBe('nice');
  });

  it('in a running batch says where it is in place of its status, with nothing to press', () => {
    const pending = (spot) => view({ status: 'Pending' }, [], { take: false, spot });
    expect(pending({ kind: SPOT.NOW }).place).toEqual({ kind: SPOT.NOW, word: 'Recording now' });
    expect(pending({ kind: SPOT.NEXT }).place.word).toBe('Next');
    expect(pending({ kind: SPOT.WAITING, place: 5, total: 9 }).place.word).toBe('Waiting, 5th of 9');
    expect(pending({ kind: SPOT.RECORDED }).line.text).toBe('Checked when the batch ends');
    const skipped = pending({ kind: SPOT.SKIPPED, why: 'the file changed' });
    expect([skipped.place.word, skipped.line]).toEqual(['Skipped by the game', { text: 'the file changed', problem: true }]);
    // Captured before: the old take's Render waits too, and its line is not the news.
    const again = view({}, [], { spot: { kind: SPOT.NOW } });
    expect([again.action, again.line, again.status]).toEqual([null, null, 'Captured']);
    // Render While Capturing has it already.
    expect(view({}, [], { spot: { kind: SPOT.RECORDED } })).toMatchObject({ place: null, action: { id: CLIP_ACTION.RENDER } });
  });

  it('says why the last batch did not capture it, and opens what that left', () => {
    const trouble = { text: STRINGS.BATCH_RESULTS.clipFailed('no_frames'), title: '', captured: false, folder: 'D:/take0016', muted: false };
    const failed = view({ status: 'Pending' }, [], { take: false, trouble });
    expect(failed.problems).toEqual([{ label: 'Failed: the game recorded no frames', title: '', muted: false }]);
    expect(failed.partial).toBe('D:/take0016');
    // Recorded once before: it is still Captured, and the new try failed.
    expect(view({}, [], { trouble }).problems[0].label).toBe('Failed: the game recorded no frames (not captured)');
    // Left out by the user's own stop: no news for a clip that has a take.
    const left = { ...trouble, text: 'Not reached', folder: '', muted: true };
    expect(view({}, [], { trouble: left }).problems).toEqual([]);
    expect(view({ status: 'Pending' }, [], { take: false, trouble: left }).problems[0].muted).toBe(true);
  });

  it('offers what comes next', () => {
    expect(view({ status: 'Pending' }, [], { take: false }).action).toBe(null);
    expect(view().action).toEqual({ id: CLIP_ACTION.RENDER, label: S.RENDER, title: '' });
    expect(view({}, [], { keys: ['s/take0015', 's/take0014'] }).action.title).toBe(S.rendersTake('take0015', true));
    expect(view({}, [{ status: 'Queued' }]).action.id).toBe(CLIP_ACTION.CANCEL);
    expect(view({}, [{ status: 'Error' }]).action).toEqual({ id: CLIP_ACTION.RENDER, label: S.RENDER_AGAIN, title: '' });
    expect(view({ status: 'Rendered' }, [{ status: 'Finished', output_path: 'E:/a.mov' }]).action.id).toBe(CLIP_ACTION.VIDEO);
    // Rendered by hand: there is no video to show.
    expect(view({ status: 'Rendered' }).action).toBe(null);
    // Captured by hand: there is no take to render.
    expect(view({}, [], { take: false }).action).toBe(null);
  });

  it('says the day of its newest take, with the take in the tooltip', () => {
    // No year on one of this year's, so the test's own date gives the words.
    const day = new Date(AT).toLocaleDateString('en-US', { month: 'short', day: 'numeric', ...(new Date().getFullYear() === 2026 ? {} : { year: 'numeric' }) });
    expect(view().day).toEqual({ text: day, title: S.capturedAt('take0015', formatWhen(AT)) });
    // No date recorded: its session folder's name has one.
    expect(view({}, [], { at: undefined, folder: 'D:/session_20261203_140500/take0015' }).day).toEqual({ text: day, title: S.capturedAt('take0015', formatWhen(AT)) });
    expect(view({}, [], { take: false }).day).toBe(null);
  });

  it('says what its render is doing', () => {
    expect(view().line).toBe(null);
    expect(view({}, [{ status: 'Rendering', progress: 45 }]).line).toEqual({ text: 'Rendering, 45%', live: true });
    expect(view({}, [{ status: 'Queued' }]).line).toEqual({ text: S.WAITING });
    expect(view({}, [{ status: 'Error' }]).line).toEqual({ text: S.RENDER_FAILED, problem: true });
    expect(view({}, [], { take: false }).line).toBe(null);
  });

  it('a take staged by a scan can be rendered, and waits only once a batch runs', () => {
    const staged = view({}, [{ status: 'Queued' }], { running: false });
    expect(staged.action.id).toBe(CLIP_ACTION.RENDER);
    expect(staged.renderable).toBe(true);
    expect(staged.line).toBe(null);
    expect(view({}, [{ status: 'Queued' }]).renderable).toBe(false);
  });

  it('says a Kill Range its take does not have, as a note, and not while a batch has it', () => {
    const streak = { kills: [[1, 1, 'K98'], [2, 2, 'K98']], start_index: 0, end_index: 0, capturedRange: { start: 0, end: 1 } };
    expect(view(streak).problems).toEqual([{ label: 'changed since', title: STRINGS.HIGHLIGHTS.changedSinceTitle(1, 2), muted: true }]);
    expect(view(streak).status).toBe('Captured');
    expect(view(streak, [], { spot: { kind: SPOT.NOW } }).problems).toEqual([]);
    expect(view({ ...streak, end_index: 1 }).problems).toEqual([]);
  });

  it('has its button off while its render starts', () => {
    const now = view({}, [], { starting: true });
    expect(now.action).toEqual({ id: CLIP_ACTION.RENDER, label: S.RENDER, off: true });
    expect(now.line).toEqual({ text: S.STARTING });
    expect(now.renderable).toBe(false);
    expect(now.renderReason).toBe(S.STARTING);
    // Its row is out of the list for a moment, and the project knows no folder.
    expect(view({}, [], { starting: true, folder: null }).line).toEqual({ text: S.STARTING });
  });

  it('an older take that starts for another clip changes nothing', () => {
    expect(view({}, [], { keys: ['s/take0015', 's/take0002'], startingKey: 's/take0002' }).action.off).toBe(undefined);
  });

  it('a take with no known folder asks for a scan', () => {
    const now = view({}, [], { folder: null });
    expect(now.needsScan).toBe(true);
    expect(now.renderReason).toBe(S.NEEDS_SCAN);
    expect(view({}, [], { take: false }).renderReason).toBe(S.NO_TAKE);
    expect(view().renderReason).toBe('');
  });

  it('offers no render for a take made for Blender', () => {
    const now = view({}, [], { mode: 'agr' });
    expect(now.action).toBe(null);
    expect(now.renderable).toBe(false);
    expect(now.renderReason).toBe(S.BLENDER_TAKE);
  });

  it('marks what is wrong with the take once, however many rows say so', () => {
    const jobs = [{ status: 'Finished', has_no_sound: true, partial: { why: 'salvaged' } }, { status: 'Finished', has_no_sound: true }];
    const labels = view({}, jobs, { warningOf: () => ({ label: '2 warnings', title: 'black' }) }).problems.map((p) => p.label);
    expect(labels).toEqual([STRINGS.RENDER.PARTIAL_TAKE_LABEL, STRINGS.RENDER.NO_SOUND_LABEL, '2 warnings']);
    expect(view().problems).toEqual([]);
  });

  it('marks a finished video that ends before its take', () => {
    const history = [{ outcome: 'finished', output_path: 'D:/a.mov', stops_short: { frames: 70, of: 120 } }];
    const job = { status: 'Finished', output_path: 'D:/a.mov', history };
    expect(view({}, [job]).problems.map((p) => p.label)).toEqual([STRINGS.RENDER.STOPS_SHORT_LABEL]);
  });
});
