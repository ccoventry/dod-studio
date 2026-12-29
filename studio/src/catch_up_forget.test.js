// The "Forget these clips" button on the message about a batch's clips that
// wait for a drive: from the catch-up's message to what it says after.

import { describe, it, expect, vi } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

import { createBatchCatchUp } from './batch_catch_up.js';
import { createForgetClips } from './catch_up_forget.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { streakUid } from './take_index.js';

const highlight = () => ({ player_index: 1, kills: [[10], [20]], start_tick: 10, end_tick: 20 });
const waiting = (session_id, unchecked, extra = {}) => ({
  session_id, project_path: null, streak_uids: [streakUid('a.dem', highlight())], streak_sources: ['a.dem'],
  blocks: [], unchecked, missing_folders: ['E:/caps'], ...extra,
});

/** The catch-up with a stand-in backend, whose batches wait in `waits`. */
function studio(batches, { yes = true, waits = new Map(batches.map((b) => [b.session_id, b.unchecked])) } = {}) {
  const demos = [{ path: 'a.dem', streaks: [highlight()] }];
  const toast = vi.fn();
  const confirm = vi.fn(async () => yes);
  const forget = vi.fn(async (id) => {
    const clips = waits.get(id) ?? 0;
    waits.delete(id);
    return clips;
  });
  const onStatusChange = vi.fn();
  const catchUp = createBatchCatchUp({
    getDemos: () => demos, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange,
    resume: { offer: vi.fn(async () => {}) },
    io: { catchUp: async () => ({ batches }), listen: async () => () => {}, toast, log: vi.fn(), showResult: vi.fn() },
    forgetClips: createForgetClips({ toast, confirm, forget }),
  });
  /** Presses the button of the `nth` message shown. */
  const press = (nth) => toast.mock.calls[nth][3].action.onClick();
  return { catchUp, toast, confirm, forget, press, waits, demos, onStatusChange };
}

describe('Forget these clips', () => {
  it('forgets the clips its message is about, and only those', async () => {
    const s = studio([waiting('session_a', 2), waiting('session_b', 1)]);
    await s.catchUp.start();
    await s.press(0);
    expect(s.confirm).toHaveBeenCalledWith(expect.stringMatching(/the folder E:\/caps.*these clips.*No video is deleted[^]*not marked Captured/), { title: 'Forget 2 clips?', confirmLabel: 'Forget these clips' });
    expect(s.forget.mock.calls).toEqual([['session_a']]);
    expect([...s.waits.keys()]).toEqual(['session_b']);
    expect(s.toast).toHaveBeenLastCalledWith("Forgot 2 clips: DoD Studio won't look for them again. No video was deleted.", 'info', expect.any(Number));
  });

  it('marks no highlight and leaves the project unchanged', async () => {
    const s = studio([waiting('session_a', 1)]);
    await s.catchUp.start();
    await s.press(0);
    expect(s.demos[0].streaks[0].status).not.toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(s.onStatusChange).not.toHaveBeenCalled();
  });

  it('is on the message of a batch whose other clips were marked in a project file that failed too', async () => {
    const checked = [{ take_key: 'session_a/b0', captured: true, source_streak_indices: [0] }];
    const s = studio([waiting('session_a', 1, { blocks: checked, project_path: 'C:/p/m.dodstudio' })]);
    await s.catchUp.start(); // no readProject: the project can't be read
    expect(s.toast.mock.calls[0]).toEqual([expect.stringContaining('Could not mark them'), 'error', 0, expect.objectContaining({ sticky: true })]);
    await s.press(0);
    expect(s.forget).toHaveBeenCalledWith('session_a');
  });

  it('leaves them waiting on a no', async () => {
    const s = studio([waiting('session_a', 2)], { yes: false });
    await s.catchUp.start();
    await s.press(0);
    expect(s.forget).not.toHaveBeenCalled();
    expect(s.toast).toHaveBeenCalledTimes(1);
  });

  it('says so when another window has settled them since', async () => {
    const s = studio([waiting('session_a', 2)], { waits: new Map() });
    await s.catchUp.start();
    await s.press(0);
    expect(s.toast).toHaveBeenLastCalledWith(expect.stringContaining('no longer wait for a drive'), 'info', expect.any(Number));
  });

  it('says why when it failed, with the button to try again', async () => {
    const s = studio([waiting('session_a', 2)]);
    s.forget.mockRejectedValueOnce('the disk is full');
    await s.catchUp.start();
    await s.press(0);
    expect(s.toast).toHaveBeenLastCalledWith('The clips were not forgotten: the disk is full', 'error', 0, expect.objectContaining({ sticky: true }));
    await s.press(1);
    expect(s.waits.size).toBe(0);
    expect(s.toast).toHaveBeenLastCalledWith(expect.stringContaining('Forgot 2 clips'), 'info', expect.any(Number));
  });
});
