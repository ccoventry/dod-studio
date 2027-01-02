// Marks that never reached the project's file are made again at a later start,
// and the backend hears what came of each batch's (batch_marks.js).
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createBatchCatchUp } from './batch_catch_up.js';
import { CURRENT_SCHEMA } from './project_migrations.js';
import { streakUid } from './take_index.js';
import { projectOpened } from './batch_marks.js';
import { STRINGS } from './strings.js';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

const PROJECT = 'C:/p/movie.dodstudio';
const streak = () => ({ player_index: 1, start_tick: 10, end_tick: 20, kills: [[10], [20]], status: 'Pending', selected: true });
const batch = (more = {}) => ({
  session_id: 's', project_path: PROJECT, streak_uids: [streakUid('a.dem', streak())], unchecked: 0,
  blocks: [{ take_key: 's/b0', captured: true, source_streak_indices: [0] }], ...more,
});

let files;
let locked;
let io;
beforeEach(() => {
  locked = false;
  files = { [PROJECT]: JSON.stringify({ version: '0.12.0', schema: CURRENT_SCHEMA, demos: [{ path: 'a.dem', name: 'a.dem', streaks: [streak()] }] }) };
  io = {
    readProject: async (path) => { if (!(path in files)) throw new Error('not found'); return files[path]; },
    writeProject: async (path, text) => { if (locked) throw new Error('being used by another process'); files[path] = text; },
    exists: async (paths) => paths.map((path) => path in files),
    listen: async () => () => {}, toast: vi.fn(), log: vi.fn(), markedInProject: vi.fn(), settleMarks: vi.fn(),
  };
});

const offer = vi.fn();
/** One start of Studio that the backend hands `batches`. */
async function start(batches, { open = null, demos = [], takes = {}, save } = {}) {
  offer.mockClear();
  await createBatchCatchUp({
    getDemos: () => demos, getTakeIndex: () => takes, getSessionPath: () => open, onStatusChange() {}, resume: { offer },
    ...(save && { saveIfOnlyChange: save }), io: { ...io, catchUp: async () => ({ batches, waiting_for_game: false }) },
  }).start();
}
const statusInFile = () => JSON.parse(files[PROJECT]).demos[0].streaks[0].status;
const toasts = () => io.toast.mock.calls.map(([text]) => text);

describe('in a project that is not open', () => {
  it('are settled once its file has them', async () => {
    await start([batch()]);
    expect(statusInFile()).toBe('Captured');
    expect(io.settleMarks.mock.calls).toEqual([[['s']]]);
  });

  it('wait for the next start when the file can\'t be written, and say so', async () => {
    locked = true;
    await start([batch()]);
    expect(io.settleMarks).not.toHaveBeenCalled();
    expect(toasts()[0]).toContain(STRINGS.BATCH_CATCH_UP.TRIES_AGAIN);

    locked = false;
    await start([batch({ marks_lost: true })]);
    expect(statusInFile()).toBe('Captured');
    expect(io.settleMarks.mock.calls).toEqual([[['s']]]);
  });

  it('of some clips, with the others on a drive that is away, wait the same way', async () => {
    locked = true;
    await start([batch({ unchecked: 1 })]);
    expect(io.settleMarks).not.toHaveBeenCalled();
    locked = false;
    await start([batch({ unchecked: 1 })]);
    expect(statusInFile()).toBe('Captured');
  });

  it('are given up, and said once, when the file holds no project', async () => {
    for (const text of ['{"demos": [', 'null']) {
      files[PROJECT] = text;
      io.settleMarks.mockClear();
      io.toast.mockClear();
      await start([batch({ marks_lost: true, watched: true })]);
      expect(io.settleMarks.mock.calls).toEqual([[['s']]]);
      expect(toasts()[0]).not.toContain(STRINGS.BATCH_CATCH_UP.TRIES_AGAIN);
    }
  });

  it('are given up when the project is gone', async () => {
    files = {};
    await start([batch({ marks_lost: true, watched: true })]);
    expect(io.settleMarks.mock.calls).toEqual([[['s']]]);
    expect(toasts()[0]).not.toContain(STRINGS.BATCH_CATCH_UP.TRIES_AGAIN);
  });

  it('of a batch Studio watched say that it closed before the save, and offer nothing more', async () => {
    const missed = { take_key: 's/b1', captured: false, source_streak_indices: [0] };
    await start([batch({ marks_lost: true, watched: true, blocks: [...batch().blocks, missed] })]);
    expect(statusInFile()).toBe('Captured');
    expect(toasts()[0]).toContain(STRINGS.BATCH_CATCH_UP.marksMade(1));
    expect(offer).not.toHaveBeenCalled();
  });

  it('say nothing when the file turns out to have them', async () => {
    await start([batch({ marks_lost: true, watched: true })]);
    io.toast.mockClear();
    io.settleMarks.mockClear();
    await start([batch({ marks_lost: true, watched: true })]);
    expect(toasts()).toEqual([]);
    expect(io.settleMarks.mock.calls).toEqual([[['s']]]);
  });
});

it('are made as the project is opened, before the user works in it', async () => {
  const demos = [{ path: 'a.dem', name: 'a.dem', streaks: [streak()] }];
  io.unsavedMarks = vi.fn(async (path) => (path === PROJECT ? [batch({ marks_lost: true, watched: true })] : []));
  await start([], { open: PROJECT, demos });
  await projectOpened('C:/p/other.dodstudio');
  expect(io.markedInProject).not.toHaveBeenCalled();
  await projectOpened(PROJECT);
  expect(demos[0].streaks[0]).toMatchObject({ status: 'Captured', selected: false });
  expect(io.markedInProject.mock.calls).toEqual([['s']]);
});

it('of a project that Studio was started with are made once, with one question about the rest', async () => {
  const demos = [{ path: 'a.dem', name: 'a.dem', streaks: [streak()] }];
  const missed = { take_key: 's/b1', captured: false, source_streak_indices: [1] };
  const cutOff = batch({ streak_uids: [...batch().streak_uids, 'a.dem|other'], blocks: [...batch().blocks, missed] });
  let loading = true;
  let answer;
  io.unsavedMarks = vi.fn(async () => [{ ...cutOff, marks_lost: true }]);
  io.wait = () => new Promise((resolve) => { setTimeout(resolve, 1); });
  const ask = vi.fn(() => new Promise((resolve) => { answer = resolve; }));
  const starting = createBatchCatchUp({
    getDemos: () => demos, getTakeIndex: () => ({}), getSessionPath: () => PROJECT, isLoading: () => loading,
    onStatusChange() {}, resume: { offer: ask }, io: { ...io, catchUp: async () => ({ batches: [cutOff], waiting_for_game: false }) },
  }).start();
  await new Promise((resolve) => { setTimeout(resolve, 5); }); // the start waits for the project
  loading = false;
  await projectOpened(PROJECT);
  await vi.waitFor(() => expect(ask).toHaveBeenCalledTimes(1));
  answer();
  await starting;
  expect(io.unsavedMarks).toHaveBeenCalledTimes(1);
  expect(ask).toHaveBeenCalledTimes(1);
  expect(toasts()).toHaveLength(1);
});

it.each([
  ['could not be written at the start', batch()],
  ['waited for the drive their project is on', batch({ blocks: [], unchecked: 1, missing_folders: ['E:/p'] })],
])('that %s are still made as the project is opened', async (_, atStart) => {
  locked = true;
  let open = null;
  const demos = [{ path: 'a.dem', name: 'a.dem', streaks: [streak()] }];
  io.unsavedMarks = async () => [batch({ marks_lost: true })];
  await createBatchCatchUp({
    getDemos: () => demos, getTakeIndex: () => ({}), getSessionPath: () => open, onStatusChange() {}, resume: { offer },
    io: { ...io, catchUp: async () => ({ batches: [atStart], waiting_for_game: false }) },
  }).start();
  expect(demos[0].streaks[0].status).toBe('Pending');
  open = PROJECT;
  await projectOpened(PROJECT);
  expect(demos[0].streaks[0].status).toBe('Captured');
});

it('that the open project turns out to have are no news', async () => {
  const demos = [{ path: 'a.dem', name: 'a.dem', streaks: [streak()] }];
  const takes = {};
  const again = () => start([batch({ marks_lost: true, watched: true })], { open: PROJECT, demos, takes });
  await again();
  io.toast.mockClear();
  io.markedInProject.mockClear();
  await again();
  expect(toasts()).toEqual([]);
  expect(io.markedInProject.mock.calls).toEqual([['s']]);
});

it("a clip the next batch captured isn't offered again after both batches' marks were lost", async () => {
  const second = { ...streak(), start_tick: 30, end_tick: 40, kills: [[30], [40]] };
  const uids = [streakUid('a.dem', streak()), streakUid('a.dem', second)];
  const block = (key, captured, index) => ({ take_key: key, captured, source_streak_indices: [index] });
  const cutOff = batch({ marks_lost: true, streak_uids: uids, blocks: [block('s/b0', true, 0), block('s/b1', false, 1)] });
  const rest = batch({ marks_lost: true, watched: true, session_id: 't', streak_uids: uids, blocks: [block('t/b0', true, 1)] });
  const demos = [{ path: 'a.dem', name: 'a.dem', streaks: [streak(), second] }];
  await start([cutOff, rest], { open: PROJECT, demos });
  expect(offer).not.toHaveBeenCalled();
  await start([cutOff], { open: PROJECT, demos });
  expect(offer).toHaveBeenCalledTimes(1);
});

it('a batch whose highlights all had their status says so without a count of 0', () => {
  expect(STRINGS.BATCH_CATCH_UP.marksMade(0)).not.toContain('0');
});

it('in the open project are left to its save', async () => {
  const demos = [{ path: 'a.dem', name: 'a.dem', streaks: [streak()] }];
  await start([batch({ marks_lost: true, watched: true })], { open: PROJECT, demos });
  expect(demos[0].streaks[0].status).toBe('Captured');
  expect(io.markedInProject.mock.calls).toEqual([['s']]);
  expect(io.settleMarks).not.toHaveBeenCalled();
});
