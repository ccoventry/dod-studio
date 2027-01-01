// Marks that never reached the project's file are made again at a later start,
// and the backend hears what came of each batch's (batch_marks.js).
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createBatchCatchUp } from './batch_catch_up.js';
import { CURRENT_SCHEMA } from './project_migrations.js';
import { streakUid } from './take_index.js';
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
async function start(batches, { open = null, demos = [], save } = {}) {
  offer.mockClear();
  await createBatchCatchUp({
    getDemos: () => demos, getTakeIndex: () => ({}), getSessionPath: () => open, onStatusChange() {}, resume: { offer },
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

it('in the open project are left to its save', async () => {
  const demos = [{ path: 'a.dem', name: 'a.dem', streaks: [streak()] }];
  await start([batch({ marks_lost: true, watched: true })], { open: PROJECT, demos });
  expect(demos[0].streaks[0].status).toBe('Captured');
  expect(io.markedInProject.mock.calls).toEqual([['s']]);
  expect(io.settleMarks).not.toHaveBeenCalled();
});
