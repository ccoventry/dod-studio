import { describe, it, expect, vi } from 'vitest';
import { capturedTakes, applyCaughtUpBatch, createBatchCatchUp, isBatchStillRunningInGame, isCatchUpMarking, isCatchUpPending, onGameWait } from './batch_catch_up.js';
import { streakUid } from './take_index.js';
import { captureOf, capturesToSave, isTakeGone } from './take_record.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { STRINGS } from './strings.js';
import { CURRENT_SCHEMA } from './project_migrations.js';

const streak = (player, first, last, extra = {}) => ({
  player_index: player,
  kills: [[first], [last]],
  start_tick: first,
  end_tick: last,
  ...extra,
});

const demos = () => [
  { path: 'a.dem', streaks: [streak(1, 10, 20), streak(2, 30, 40), streak(3, 50, 60)] },
  { path: 'b.dem', streaks: [streak(1, 70, 80)] },
];

const uid = (path, s) => streakUid(path, { ...s });

// A batch over a.dem's first two highlights (merged into one take) and
// b.dem's, whose take is missing.
function batch(d, extra = {}) {
  return {
    session_id: 'session_x',
    project_path: null,
    streak_uids: [uid('a.dem', d[0].streaks[0]), uid('a.dem', d[0].streaks[1]), uid('b.dem', d[1].streaks[0])],
    blocks: [
      { take_key: 'session_x/chain_01_b0', captured: true, source_streak_indices: [0, 1] },
      { take_key: 'session_x/chain_02_b0', captured: false, source_streak_indices: [2] },
    ],
    ...extra,
  };
}

describe('a highlight set aside with its demo (#1972)', () => {
  it('gets its status from a batch caught up on, as a change to save', () => {
    const d = demos();
    d[0].setAside = [d[0].streaks.shift()];
    const caught = { ...batch(demos()) };
    expect(applyCaughtUpBatch(caught, d, {})).toMatchObject({ marked: 2, changed: true });
    expect(d[0].setAside[0].status).toBe(HIGHLIGHT_STATUS.CAPTURED);
  });
});

describe('capturedTakes', () => {
  it('maps each captured block to the highlights it covers', () => {
    const d = demos();
    expect(capturedTakes(batch(d))).toMatchObject([
      { takeKey: 'session_x/chain_01_b0', uids: [uid('a.dem', d[0].streaks[0]), uid('a.dem', d[0].streaks[1])] },
    ]);
  });

  it('records the settings the manifest captured with, and their rate', () => {
    const d = demos();
    const settings = { hash: 'v1-0123456789abcdef', fps: 60, width: 1920, lines: ['mirv_fov 90'] };
    const takeIndex = {};
    applyCaughtUpBatch(batch(d, { capture_mode: 'obs', capture_fps: 300, capture_settings: settings }), d, takeIndex);
    const record = captureOf(takeIndex, 'session_x/chain_01_b0');
    expect(record.settings).toEqual(settings);
    expect(record.capture_fps).toBe(60);
  });

  it('a manifest from before the settings records none', () => {
    const d = demos();
    const takeIndex = {};
    applyCaughtUpBatch(batch(d, { capture_mode: 'frame_sequence', capture_fps: 300, capture_settings: null }), d, takeIndex);
    const record = captureOf(takeIndex, 'session_x/chain_01_b0');
    expect(record.settings).toBeUndefined();
    expect(record.capture_fps).toBe(300);
  });

  it('skips a block whose indices are out of range', () => {
    const b = { streak_uids: ['u0'], blocks: [{ take_key: 'k', captured: true, source_streak_indices: [5] }] };
    expect(capturedTakes(b)).toEqual([]);
  });
});

describe('applyCaughtUpBatch', () => {
  it('marks the captured highlights and records the take', () => {
    const d = demos();
    const takeIndex = {};
    const result = applyCaughtUpBatch(batch(d), d, takeIndex);
    expect(result).toEqual({ captured: 1, total: 2, marked: 2, markedRendered: 0, noVideo: 0, wrongSize: 0, obsSalvaged: 0, obsStateUnreadable: 0, changed: true });
    expect(d[0].streaks.map((s) => s.status)).toEqual([HIGHLIGHT_STATUS.CAPTURED, HIGHLIGHT_STATUS.CAPTURED, undefined]);
    expect(d[1].streaks[0].status).toBeUndefined();
    expect(Object.keys(takeIndex)).toEqual(['session_x/chain_01_b0']);
  });

  it('marks Rendered a take whose clip was rendered and deleted before Studio closed (#861)', () => {
    const d = demos();
    const b = batch(d);
    b.blocks[0].rendered = true;
    const result = applyCaughtUpBatch(b, d, {});
    expect(d[0].streaks.map((s) => s.status)).toEqual([HIGHLIGHT_STATUS.RENDERED, HIGHLIGHT_STATUS.RENDERED, undefined]);
    expect(result).toMatchObject({ marked: 2, markedRendered: 2 });
  });

  it('says how many were marked each way', () => {
    const say = STRINGS.BATCH_CATCH_UP.caughtUp;
    expect(say(129, 342, 129, 35)).toContain('94 highlights marked Captured. 35 highlights marked Rendered');
    expect(say(2, 2, 2)).toContain('2 highlights marked Captured.');
    expect(say(2, 2, 2)).not.toContain('Rendered');
  });

  it('keeps a verified Rendered and overrules a hand-set one', () => {
    const d = demos();
    d[0].streaks[0].status = HIGHLIGHT_STATUS.RENDERED;
    d[0].streaks[1].status = HIGHLIGHT_STATUS.RENDERED;
    d[0].streaks[1].statusByHand = true;
    applyCaughtUpBatch(batch(d), d, {});
    expect(d[0].streaks[0].status).toBe(HIGHLIGHT_STATUS.RENDERED);
    expect(d[0].streaks[1].status).toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(d[0].streaks[1].statusByHand).toBeUndefined();
  });

  it('counts a cleared hand-set status as a change even when its take is already known (#2041)', () => {
    const d = demos();
    const takeIndex = {};
    applyCaughtUpBatch(batch(d), d, takeIndex);
    d[0].streaks[0].statusByHand = true;
    const result = applyCaughtUpBatch(batch(d), d, takeIndex);
    expect(result.marked).toBe(0);
    expect(result.changed).toBe(true);
    expect(d[0].streaks[0].statusByHand).toBeUndefined();
  });

  it('counts capture facts that reach a known take of a captured highlight as a change, once (#2041)', () => {
    const d = demos();
    const takeIndex = { 'session_x/chain_01_b0': [uid('a.dem', d[0].streaks[0]), uid('a.dem', d[0].streaks[1])] };
    d[0].streaks[0].status = HIGHLIGHT_STATUS.CAPTURED;
    d[0].streaks[1].status = HIGHLIGHT_STATUS.CAPTURED;
    expect(applyCaughtUpBatch(batch(d), d, takeIndex).changed).toBe(true);
    expect(captureOf(takeIndex, 'session_x/chain_01_b0')).toBeTruthy();
    expect(applyCaughtUpBatch(batch(d), d, takeIndex).changed).toBe(false);
  });
});

describe('a take the batch rendered and deleted before Studio closed', () => {
  it('is noted as gone, so its clip goes back to the take it still has', () => {
    const d = demos();
    const b = batch(d);
    b.blocks[0].rendered = true;
    const index = {};
    applyCaughtUpBatch(b, d, index);
    expect(isTakeGone(index, 'session_x/chain_01_b0')).toBe(true);
    expect(applyCaughtUpBatch(b, d, index).changed).toBe(false);
  });
});

const fakeResume = () => ({ offer: vi.fn(async () => {}) });

function fakeIo(overrides = {}) {
  return {
    catchUp: vi.fn(async () => ({ batches: [], waiting_for_game: false })),
    readProject: vi.fn(),
    writeProject: vi.fn(async () => {}),
    exists: vi.fn(async (paths) => paths.map((path) => path === 'C:/projects/match.json')),
    listen: vi.fn(async () => () => {}),
    toast: vi.fn(),
    ...overrides,
  };
}

/** What the message about clips that wait for a drive is shown with: it stays, with a button. */
const forgetButton = (label) => [0, { sticky: true, action: { label, onClick: expect.any(Function) } }];

describe('createBatchCatchUp', () => {
  it('marks a batch with no project in the open queue', async () => {
    const d = demos();
    const onStatusChange = vi.fn();
    const io = fakeIo({ catchUp: vi.fn(async () => ({ batches: [batch(d)], waiting_for_game: false })) });
    const takeIndex = {};
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => takeIndex, getSessionPath: () => null, onStatusChange, io });
    await c.start();
    expect(d[0].streaks[0].status).toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(onStatusChange).toHaveBeenCalledTimes(1);
    expect(io.toast).toHaveBeenCalledWith(expect.stringContaining('1 of 2 clips'), 'info');
    expect(io.listen).toHaveBeenCalledWith('batch_catch_up', expect.any(Function));
  });

  it('says why for a take whose video stops early, as an error that stays up, and leaves its highlight unmarked', async () => {
    const d = demos();
    const caught = batch(d);
    caught.blocks[1] = { ...caught.blocks[1], cut_short: true, short_take: { video_secs: 1.8, audio_secs: 10 } };
    const io = fakeIo({ catchUp: vi.fn(async () => ({ batches: [caught], waiting_for_game: false })) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.start();
    expect(d[1].streaks[0].status).not.toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(io.toast).toHaveBeenCalledWith(expect.stringMatching(/1 of 2 clips.*1 not marked Captured: its video stops early \(partial take\)/), 'error', 12000);
  });

  it('says why for a batch of nothing but takes whose video stops early', async () => {
    const d = demos();
    const caught = batch(d);
    caught.blocks = caught.blocks.map((block) => ({ ...block, captured: false, cut_short: true, short_take: { video_secs: 1.8, audio_secs: 10 } }));
    const io = fakeIo();
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.applyBatches([caught]);
    expect(io.toast.mock.calls).toEqual([
      [expect.stringMatching(/0 of 2 clips.*2 not marked Captured: their video stops early \(partial takes\)/), 'error', 12000]]);
  });

  it('says how many clips still need rendering and where, in the open queue and in a project file', async () => {
    const d = demos();
    const io = fakeIo({ toRender: vi.fn(async () => ({ clips: 1, copy: false })), readProject: vi.fn(async () => JSON.stringify({ schema: CURRENT_SCHEMA, demos: demos() })) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    const [open, inFile] = [batch(d), batch(d, { project_path: 'C:/projects/match.json' })];
    await c.applyBatches([open, inFile]);
    expect(io.toRender.mock.calls).toEqual([[open], [inFile]]);
    expect(io.toast).toHaveBeenCalledTimes(2);
    io.toast.mock.calls.forEach((call) => expect(call).toEqual([
      expect.stringContaining(' 1 clip still needs rendering: press Scan for Takes and Start Render Batch in the Render tab.'), 'info', 12000]));
  });

  it('says why for a clip of another picture size, as an error, and leaves its highlight unmarked', async () => {
    const d = demos();
    const caught = batch(d);
    caught.blocks[1] = { ...caught.blocks[1], wrong_size: { asked: [854, 480], got: [640, 480] } };
    const io = fakeIo({ catchUp: vi.fn(async () => ({ batches: [caught], waiting_for_game: false })) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.start();
    expect(d[1].streaks[0].status).not.toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(io.toast).toHaveBeenCalledWith(expect.stringMatching(/1 of 2 clips.*1 not marked Captured: the game captured another picture size/), 'error');
  });

  it("says why for a take whose FFmpeg never started, as an error, and leaves its highlight unmarked (#2082)", async () => {
    const d = demos();
    const caught = batch(d);
    caught.blocks[1] = { ...caught.blocks[1], no_video: true };
    const io = fakeIo({ catchUp: vi.fn(async () => ({ batches: [caught], waiting_for_game: false })) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.start();
    expect(d[1].streaks[0].status).not.toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(io.toast).toHaveBeenCalledWith(expect.stringMatching(/1 of 2 clips.*1 captured no video: HLAE's FFmpeg never started.*ffmpeg\.ini/), 'error');
  });

  it("says why for an OBS take salvaged after OBS's stop failed, as an error, and leaves its highlight unmarked (#2066)", async () => {
    const d = demos();
    const caught = batch(d);
    caught.blocks[1] = { ...caught.blocks[1], obs_salvaged: true };
    const io = fakeIo({ catchUp: vi.fn(async () => ({ batches: [caught], waiting_for_game: false })) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.start();
    expect(d[1].streaks[0].status).not.toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(io.toast).toHaveBeenCalledWith(expect.stringMatching(/1 of 2 clips.*1 not marked Captured: OBS's stop failed at the clip's end/), 'error');
  });

  it("says why for an OBS take whose note can't be read, as an error, and leaves its highlight unmarked", async () => {
    const d = demos();
    const caught = batch(d);
    caught.blocks[1] = { ...caught.blocks[1], obs_state_unreadable: true };
    const io = fakeIo({ catchUp: vi.fn(async () => ({ batches: [caught], waiting_for_game: false })) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.start();
    expect(d[1].streaks[0].status).not.toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(io.toast).toHaveBeenCalledWith(expect.stringMatching(/1 of 2 clips.*1 not marked Captured: its OBS note can't be read, so the take may be cut off/), 'error');
  });

  it('unticks the captured highlights in the open queue and leaves the missing one ticked', async () => {
    const d = demos();
    d.forEach((demo) => demo.streaks.forEach((s) => { s.selected = true; }));
    const io = fakeIo({ catchUp: vi.fn(async () => ({ batches: [batch(d)], waiting_for_game: false })) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.start();
    expect(d[0].streaks.map((s) => s.selected)).toEqual([false, false, true]);
    expect(d[1].streaks[0].selected).toBe(true);
  });

  it('leaves the tick of a clip captured alone', async () => {
    const d = demos();
    d.forEach((demo) => demo.streaks.forEach((s) => { s.selected = true; }));
    const io = fakeIo({ catchUp: vi.fn(async () => ({ batches: [{ ...batch(d), one_alone: true }], waiting_for_game: false })) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.start();
    expect(d[0].streaks[0].status).toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(d.flatMap((demo) => demo.streaks.map((s) => s.selected))).not.toContain(false);
  });

  // The project marked in its file while it isn't the open one: how many
  // times the file was written, and what of its highlights is still ticked.
  async function ticksLeftInFile(extra, { alreadyMarked = false, log = vi.fn() } = {}) {
    const saved = demos();
    saved.forEach((demo) => demo.streaks.forEach((s) => { s.selected = true; }));
    const caught = batch(saved, { project_path: 'C:/projects/match.json', ...extra });
    const takeIndex = {};
    if (alreadyMarked) applyCaughtUpBatch(caught, saved, takeIndex);
    const file = JSON.stringify({ schema: CURRENT_SCHEMA, demos: saved, takeIndex, takeCaptures: capturesToSave(takeIndex) });
    const io = fakeIo({ readProject: vi.fn(async () => file), log });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.applyBatches([caught]);
    expect(io.writeProject).toHaveBeenCalledTimes(1);
    const data = JSON.parse(io.writeProject.mock.calls[0][1]);
    expect(data.demos[0].streaks[0].status).toBe(HIGHLIGHT_STATUS.CAPTURED);
    return data.demos.map((demo) => demo.streaks.map((s) => s.selected));
  }

  it('unticks the captured highlights in a project file that is not open, and leaves the missing one ticked', async () => {
    const log = vi.fn();
    expect(await ticksLeftInFile({}, { log })).toEqual([[false, false, true], [true]]);
    expect(log).toHaveBeenCalledWith(STRINGS.BATCH_UNTICK.fileLogLine('match.json', 2, 0));
  });

  it('writes the file for its ticks alone when it already has the marks', async () => {
    expect(await ticksLeftInFile({}, { alreadyMarked: true })).toEqual([[false, false, true], [true]]);
  });

  it('leaves the tick of a clip captured alone in the file too', async () => {
    expect(await ticksLeftInFile({ one_alone: true })).toEqual([[true, true, true], [true]]);
  });

  it('keeps keys this build does not know, backing a schema 1 file up first', async () => {
    const saved = demos();
    const file = JSON.stringify({ version: '0.12.0', demos: saved, settings: { a: 1 }, profile: 'FOTW' });
    const io = fakeIo({ readProject: vi.fn(async () => file) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.applyBatches([batch(saved, { project_path: 'C:/projects/match.json' })]);

    const [[backup, backedUp], [path, written]] = io.writeProject.mock.calls;
    expect(backup).toMatch(new RegExp(`^C:/projects/match\\.before-v${CURRENT_SCHEMA}-.*\\.dodstudio$`));
    expect(backedUp).toBe(file);
    expect(path).toBe('C:/projects/match.json');
    expect(JSON.parse(written)).toMatchObject({ schema: CURRENT_SCHEMA, saveNeeds: 1, settings: { a: 1 }, profile: 'FOTW' });
    expect(io.toast).toHaveBeenCalledWith(expect.stringContaining(`Backup: ${backup}`), 'info');
  });

  it('keeps the schema of a newer file, with no backup', async () => {
    const saved = demos();
    const file = JSON.stringify({ schema: 9, saveNeeds: 1, demos: saved, settings: { a: 1 } });
    const io = fakeIo({ readProject: vi.fn(async () => file) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.applyBatches([batch(saved, { project_path: 'C:/projects/match.json' })]);

    expect(io.writeProject).toHaveBeenCalledTimes(1);
    expect(JSON.parse(io.writeProject.mock.calls[0][1])).toMatchObject({ schema: 9, settings: { a: 1 } });
  });

  it('leaves a file that needs a newer build alone, and says so', async () => {
    const saved = demos();
    const file = JSON.stringify({ schema: 9, saveNeeds: 2, demos: saved });
    const io = fakeIo({ readProject: vi.fn(async () => file) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.applyBatches([batch(saved, { project_path: 'C:/projects/match.json' })]);

    expect(io.writeProject).not.toHaveBeenCalled();
    expect(io.toast).toHaveBeenCalledWith(expect.stringContaining('needs a newer DoD Studio'), 'error');
  });

  it('marks a batch in its project file when that project is not open', async () => {
    const saved = demos();
    const file = JSON.stringify({ version: '0.12.0', demos: saved });
    const io = fakeIo({ readProject: vi.fn(async () => file) });
    const onStatusChange = vi.fn();
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange, io });
    await c.applyBatches([batch(saved, { project_path: 'C:/projects/match.json' })]);

    expect(io.readProject).toHaveBeenCalledWith('C:/projects/match.json');
    const [path, written] = io.writeProject.mock.calls.at(-1);
    expect(path).toBe('C:/projects/match.json');
    const data = JSON.parse(written);
    expect(data.demos[0].streaks[0].status).toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(Object.keys(data.takeIndex)).toEqual(['session_x/chain_01_b0']);
    expect(onStatusChange).not.toHaveBeenCalled();
    expect(io.toast).toHaveBeenCalledWith(expect.stringContaining('match.json'), 'info');
  });

  it('leaves a project file that already holds the batch alone, and says so (#2041)', async () => {
    const saved = demos();
    const takeIndex = {};
    applyCaughtUpBatch(batch(saved), saved, takeIndex);
    const file = JSON.stringify({ version: '0.12.0', demos: saved, takeIndex, takeCaptures: capturesToSave(takeIndex) });
    const io = fakeIo({ readProject: vi.fn(async () => file) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.applyBatches([batch(saved, { project_path: 'C:/projects/match.json' })]);
    expect(io.writeProject).not.toHaveBeenCalled();
    expect(io.toast).toHaveBeenCalledWith(expect.stringContaining('Nothing was marked: none of its highlights are in the project match.json'), 'info');
  });

  it('marks the open queue when the batch came from the open project', async () => {
    const d = demos();
    const io = fakeIo();
    const onStatusChange = vi.fn();
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => 'p.json', onStatusChange, io });
    await c.applyBatches([batch(d, { project_path: 'p.json' })]);
    expect(io.readProject).not.toHaveBeenCalled();
    expect(d[0].streaks[1].status).toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(onStatusChange).toHaveBeenCalled();
  });

  it('saves the open project when the marks are its only change, and says so (#1344)', async () => {
    const d = demos();
    const io = fakeIo();
    const onStatusChange = vi.fn();
    const saveIfOnlyChange = vi.fn(async (change) => ({ result: await change(), saved: true }));
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => 'p.json', onStatusChange, saveIfOnlyChange, io });
    await c.applyBatches([batch(d, { project_path: 'p.json' })]);
    expect(saveIfOnlyChange).toHaveBeenCalledTimes(1);
    expect(onStatusChange).toHaveBeenCalled();
    expect(d[0].streaks[1].status).toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(io.toast.mock.calls[0][0]).toContain('Saved them in the open project.');
  });

  it('says nothing of saving when the open project had other unsaved edits', async () => {
    const d = demos();
    const io = fakeIo();
    const saveIfOnlyChange = vi.fn(async (change) => ({ result: await change(), saved: false }));
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => 'p.json', onStatusChange: vi.fn(), saveIfOnlyChange, io });
    await c.applyBatches([batch(d, { project_path: 'p.json' })]);
    expect(io.toast.mock.calls[0][0]).not.toContain('Saved');
  });

  it('says so when the project file cannot be read', async () => {
    const io = fakeIo({ readProject: vi.fn(async () => { throw new Error('gone'); }) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.applyBatches([batch(demos(), { project_path: 'gone.json' })]);
    expect(io.writeProject).not.toHaveBeenCalled();
    expect(io.toast).toHaveBeenCalledWith(expect.stringContaining('Could not mark them in the project gone.json'), 'error');
  });

  it('toasts when the check itself fails', async () => {
    const io = fakeIo({ catchUp: vi.fn(async () => { throw 'boom'; }) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.start();
    expect(io.toast).toHaveBeenCalledWith(expect.stringContaining('boom'), 'error');
  });
  it('offers the clips the newest unfinished batch never got to, once', async () => {
    const d = demos();
    const resume = fakeResume();
    const done = { ...batch(d, { session_id: 'session_y' }), blocks: batch(d).blocks.map((b) => ({ ...b, captured: true })) };
    const c = createBatchCatchUp({ resume, getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io: fakeIo() });
    const unfinished = batch(d);
    await c.applyBatches([unfinished, done]);
    expect(resume.offer).toHaveBeenCalledTimes(1);
    expect(resume.offer).toHaveBeenCalledWith(unfinished, expect.objectContaining({ captured: 1, total: 2 }));
  });

  it('marks the clips it found, and offers nothing, while a capture drive is not connected', async () => {
    const d = demos();
    const away = batch(d, { blocks: batch(d).blocks.slice(0, 1), unchecked: 1, missing_folders: ['E:/caps'] });
    const io = fakeIo({ catchUp: vi.fn(async () => ({ batches: [away] })), showResult: vi.fn() });
    const resume = fakeResume();
    const c = createBatchCatchUp({ resume, getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.start();
    expect(d[0].streaks[0].status).toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(resume.offer).not.toHaveBeenCalled();
    expect(io.toast.mock.calls).toEqual([
      [expect.stringMatching(/1 of 1 clip.* 1 more could not be checked\.$/), 'info'],
      [expect.stringMatching(/^1 clip of a capture batch that ran while DoD Studio was closed could not be checked: the folder E:\/caps can't be reached.*drive connected\.$/), 'info', ...forgetButton('Forget this clip')],
    ]);
  });

  it('does not say that none of the clips are on disk when none could be looked for', async () => {
    const d = demos();
    const away = batch(d, { blocks: [], unchecked: 2, missing_folders: ['E:/caps'] });
    const io = fakeIo({ catchUp: vi.fn(async () => ({ batches: [away] })), showResult: vi.fn() });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.start();
    expect(io.toast.mock.calls).toEqual([[expect.stringMatching(/^2 clips of a capture batch .* could not be checked: the folder E:\/caps can't be reached/), 'info', ...forgetButton('Forget these clips')]]);
    expect(io.toast.mock.calls[0][0]).not.toContain('on disk');
    expect(io.showResult).not.toHaveBeenCalled(); // Last Batch would show a batch of no clips
  });

  it('leaves what the user made of a marked clip alone while the rest wait, and marks only those once their drive is back', async () => {
    const d = demos();
    const [first] = d[0].streaks;
    const last = d[1].streaks[0];
    const [marked, waited] = batch(d).blocks;
    const resume = fakeResume();
    const io = fakeIo();
    const c = createBatchCatchUp({ resume, getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    const waits = { unchecked: 1, missing_folders: ['E:/caps'] };
    await c.applyBatches([batch(d, { ...waits, blocks: [marked] })]);
    expect(first.status).toBe(HIGHLIGHT_STATUS.CAPTURED);
    Object.assign(first, { status: 'Pending', statusByHand: true, selected: true });
    last.selected = true;
    await c.applyBatches([batch(d, { ...waits, blocks: [], others_checked: true })]);
    expect([first.status, first.selected]).toEqual(['Pending', true]);
    expect(io.toast).toHaveBeenLastCalledWith(expect.stringMatching(/^1 clip of a capture batch .* Its other clips were checked at an earlier start\.$/), 'info', ...forgetButton('Forget this clip'));
    await c.applyBatches([batch(d, { blocks: [{ ...waited, captured: true }], others_checked: true })]);
    expect([first.status, first.selected]).toEqual(['Pending', true]);
    expect([last.status, last.selected]).toEqual([HIGHLIGHT_STATUS.CAPTURED, false]);
    expect(io.toast).toHaveBeenLastCalledWith(expect.stringContaining('Its other clips were checked at an earlier start.'), 'success');
    expect(resume.offer).not.toHaveBeenCalled();
  });

  it('offers the missing clips it could look for, while others wait for their drive', async () => {
    const d = demos();
    const resume = fakeResume();
    const io = fakeIo({ showResult: vi.fn() });
    const c = createBatchCatchUp({ resume, getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    const away = batch(d, { unchecked: 1, missing_folders: ['E:/caps'] });
    await c.applyBatches([away]);
    expect(io.showResult).toHaveBeenCalledTimes(1);
    expect(resume.offer).toHaveBeenCalledWith(away, expect.objectContaining({ captured: 1, total: 2 }));
  });

  it('leaves the project file unread when no clip was captured', async () => {
    const d = demos();
    const none = batch(d, { project_path: 'E:/p/movie.dodstudio' });
    none.blocks = none.blocks.map((b) => ({ ...b, captured: false }));
    const io = fakeIo({ readProject: vi.fn(async () => { throw new Error('no such drive'); }) });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.applyBatches([none]);
    expect(io.readProject).not.toHaveBeenCalled();
    expect(io.toast.mock.calls).toEqual([[expect.stringContaining('0 of 2 clips'), 'info']]);
  });

  it('waits for a project being opened when no clip was captured too, so Last Batch and the offer go by its queue', async () => {
    const d = demos();
    const none = batch(d);
    none.blocks = none.blocks.map((b) => ({ ...b, captured: false }));
    let queue = [];
    const drawnFrom = [];
    const resume = { offer: vi.fn(async () => { drawnFrom.push(['offer', queue]); }) };
    const io = fakeIo({ wait: async () => { queue = d; }, showResult: (_batch, shown) => { drawnFrom.push(['result', shown]); } });
    const c = createBatchCatchUp({ resume, getDemos: () => queue, getTakeIndex: () => ({}), getSessionPath: () => null, isLoading: () => queue !== d, onStatusChange: vi.fn(), io });
    await c.applyBatches([none]);
    expect(drawnFrom).toEqual([['result', d], ['offer', d]]);
  });

  it('offers nothing when every clip is on disk', async () => {
    const d = demos();
    const resume = fakeResume();
    const done = { ...batch(d), blocks: batch(d).blocks.map((b) => ({ ...b, captured: true })) };
    const c = createBatchCatchUp({ resume, getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io: fakeIo() });
    await c.applyBatches([done]);
    expect(resume.offer).not.toHaveBeenCalled();
  });

  it('holds Start while a game may still be capturing, until the check after it closes', async () => {
    let onEvent = null;
    const io = fakeIo({
      catchUp: vi.fn(async () => ({ batches: [], waiting_for_game: true })),
      listen: vi.fn(async (_name, handler) => { onEvent = handler; return () => {}; }),
    });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    const seen = [];
    onGameWait(() => seen.push(isBatchStillRunningInGame()));
    await c.start();
    expect(isBatchStillRunningInGame()).toBe(true);
    expect(io.toast).toHaveBeenCalledWith(expect.stringContaining('may still be capturing'), 'info', expect.any(Number));
    await onEvent({ payload: [] });
    expect(isBatchStillRunningInGame()).toBe(false);
    expect(seen).toEqual([true, false]);
  });

  it('hands Last Batch each batch once it is marked, before it offers the rest', async () => {
    const d = demos();
    const order = [];
    const resume = { offer: vi.fn(async () => { order.push('offer'); }) };
    const showResult = vi.fn((_batch, queue) => order.push(queue[0].streaks[0].status));
    const caught = batch(d);
    const c = createBatchCatchUp({ resume, getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io: fakeIo({ showResult }) });
    await c.applyBatches([caught]);
    expect(showResult).toHaveBeenCalledWith(caught, d);
    expect(order).toEqual([HIGHLIGHT_STATUS.CAPTURED, 'offer']);
  });

  it('does not hold Start when the check after the game came before the reply', async () => {
    let onEvent = null;
    const io = fakeIo({
      listen: vi.fn(async (_name, handler) => { onEvent = handler; return () => {}; }),
      catchUp: vi.fn(async () => {
        await onEvent({ payload: [] });
        return { batches: [], waiting_for_game: true };
      }),
    });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.start();
    expect(isBatchStillRunningInGame()).toBe(false);
  });

  it('is pending from the first question to the backend until the clips are marked (#1963)', async () => {
    const seen = [];
    const resume = { ...fakeResume(), offer: vi.fn(async () => { seen.push(isCatchUpPending()); }) };
    const d = demos();
    const io = fakeIo({ catchUp: vi.fn(async () => { seen.push(isCatchUpPending()); return { batches: [batch(d)], waiting_for_game: false }; }) });
    const c = createBatchCatchUp({ resume, getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    const done = c.start();
    expect(isCatchUpPending()).toBe(true);
    await done;
    expect(seen.length).toBeGreaterThan(0);
    expect(seen.every(Boolean)).toBe(true);
    expect(isCatchUpPending()).toBe(false);
  });

  it('is pending while the old batch\'s game still runs, until its clips are marked', async () => {
    let onEvent;
    const d = demos();
    const io = fakeIo({
      listen: vi.fn(async (_name, handler) => { onEvent = handler; }),
      catchUp: vi.fn(async () => ({ batches: [], waiting_for_game: true })),
    });
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.start();
    expect(isCatchUpPending()).toBe(true);
    const marked = onEvent({ payload: [batch(d)] });
    expect(isCatchUpPending()).toBe(true);
    await marked;
    expect(isCatchUpPending()).toBe(false);
  });

  it('holds the rows until Start Capture runs for the rest, not only until the offer (#1993)', async () => {
    const marking = {};
    const note = (at) => async () => { marking[at] = isCatchUpMarking(); return true; };
    const d = demos();
    const io = fakeIo({ catchUp: vi.fn(async () => ({ batches: [batch(d)], waiting_for_game: false })) });
    let c;
    const startCapture = async () => {
      await note('started')();
      // An empty second answer from the backend changes nothing.
      await c.applyBatches([]);
      await note('answeredAgain')();
    };
    c = createBatchCatchUp({ getDemos: () => d, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io,
      resumeIo: { confirm: note('asked'), toast: vi.fn(), showHighlights: vi.fn() }, startCapture });
    await c.start();
    expect(marking).toEqual({ asked: true, started: false, answeredAgain: false });
    expect(isCatchUpMarking()).toBe(false);
  });

  it('is not pending after a check that failed', async () => {
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(),
      io: fakeIo({ catchUp: vi.fn(async () => { throw new Error('no'); }) }) });
    await c.start();
    expect(isCatchUpPending()).toBe(false);
  });

  it('does not hold Start when it could not listen for the end of the wait', async () => {
    const io = fakeIo({
      listen: vi.fn(async () => { throw new Error('no events'); }),
      catchUp: vi.fn(async () => ({ batches: [], waiting_for_game: true })),
    });
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    const c = createBatchCatchUp({ resume: fakeResume(), getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: vi.fn(), io });
    await c.start();
    err.mockRestore();
    expect(isBatchStillRunningInGame()).toBe(false);
  });
});

describe('a caught-up batch keeps how it was captured (#439)', () => {
  it('records the batch settings and the take folder, but no capture time it cannot know', () => {
    const d = demos();
    const takeIndex = {};
    const b = batch(d, { session_id: 'session_x', capture_mode: 'agr', capture_fps: 300, agr_fps: 120 });
    b.blocks[0].take_folder = 'D:/caps/session_x/chain_01_b0';
    applyCaughtUpBatch(b, d, takeIndex);
    const record = captureOf(takeIndex, 'session_x/chain_01_b0');
    expect(record).toMatchObject({ session_id: 'session_x', capture_mode: 'agr', capture_fps: 120, take_folder: 'D:/caps/session_x/chain_01_b0' });
    expect(record.captured_at).toBeUndefined();
  });
});
