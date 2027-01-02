// The message about clips that wait for a drive and its "Forget these clips"
// button: from the catch-up's message to what it says after.

import { describe, it, expect, vi } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

import { createBatchCatchUp, isCatchUpPending } from './batch_catch_up.js';
import { HIGHLIGHT_STATUS } from './status_colors.js';
import { streakUid } from './take_index.js';

const highlight = () => ({ player_index: 1, kills: [[10], [20]], start_tick: 10, end_tick: 20 });
const waiting = (session_id, unchecked, extra = {}) => ({
  session_id, project_path: null, streak_uids: [streakUid('a.dem', highlight())], streak_sources: ['a.dem'],
  blocks: [], unchecked, missing_folders: ['E:/caps'], ...extra,
});
const clip = (session_id, captured = true) => ({ take_key: `${session_id}/b0`, captured, source_streak_indices: [0] });
const LOOKING = expect.stringContaining('Looking whether the drive is connected');
const stays = expect.objectContaining({ sticky: true, action: expect.anything() });

/** The catch-up with a stand-in backend. `disk` holds what it finds for each
 *  batch when it looks again: the batch as it still waits, unless a test
 *  changes it; a batch taken out is settled. `offerFor` is what the real offer to
 *  capture the rest needs, in place of a stand-in. */
function studio(batches, { yes = true, demos = [{ path: 'a.dem', streaks: [highlight()] }], offerFor } = {}) {
  const disk = new Map(batches.map((b) => [b.session_id, { ...b, blocks: [] }]));
  const looking = { remove: vi.fn() };
  const toast = vi.fn(() => looking);
  const confirm = vi.fn(async () => yes);
  const checkAgain = vi.fn(async (ids) => ids.map((id) => disk.get(id)).filter(Boolean));
  const forget = vi.fn(async (id) => {
    const clips = disk.get(id)?.unchecked ?? 0;
    disk.delete(id);
    return clips;
  });
  const onStatusChange = vi.fn();
  const offer = vi.fn(async () => {});
  const catchUp = createBatchCatchUp({
    getDemos: () => demos, getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange,
    ...(offerFor || { resume: { offer } }),
    io: { catchUp: async () => ({ batches }), checkAgain, listen: async () => () => {}, toast, log: vi.fn(), showResult: vi.fn() },
    forgetIo: { confirm, forget },
  });
  /** The messages shown, but for the one while it looks for the drive. */
  const said = () => toast.mock.calls.filter(([text]) => !text.startsWith('Looking whether'));
  /** Presses the button of the message shown last. */
  const press = () => said().at(-1)[3].action.onClick();
  return { catchUp, toast, looking, said, confirm, checkAgain, forget, press, disk, demos, onStatusChange, offer };
}

describe('Forget these clips', () => {
  it('says once that the clips of all batches wait, and asks once to forget them', async () => {
    const s = studio([waiting('session_a', 3), waiting('session_b', 2), waiting('session_c', 1, { missing_folders: ['E:/caps', 'Q:/more'] })]);
    await s.catchUp.start();
    expect(s.said()).toEqual([[
      "6 clips of 3 capture batches that ran while DoD Studio was closed could not be checked: the folders E:/caps, Q:/more can't be reached. Studio checks them the next time it starts with the drive connected.",
      'info', 0, stays,
    ]]);
    await s.press();
    expect(s.confirm.mock.calls).toEqual([[
      expect.stringMatching(/^6 clips of 3 capture batches wait for the folders E:\/caps, Q:\/more\. .*No video is deleted\.\n\nThis can't be undone: if drives E: and Q: come back, /),
      { title: 'Forget 6 clips?', confirmLabel: 'Forget these clips', destructive: true },
    ]]);
    expect(s.forget.mock.calls).toEqual([['session_a'], ['session_b'], ['session_c']]);
    expect(s.said()).toHaveLength(2);
    expect(s.toast).toHaveBeenLastCalledWith("Forgot 6 clips: DoD Studio won't look for them again. No video was deleted.", 'info', expect.any(Number));
  });

  it('names one drive once, three as a list, and none when a folder has no letter', async () => {
    const s = studio([waiting('session_a', 1, { missing_folders: ['e:/one', 'E:/two'] })], { yes: false });
    await s.catchUp.start();
    await s.press();
    expect(s.confirm.mock.calls[0][0]).toContain('if drive E: comes back, DoD Studio does not check this clip');
    const network = studio([waiting('session_a', 1, { missing_folders: ['//nas/caps', 'E:/two'] })], { yes: false });
    await network.catchUp.start();
    await network.press();
    expect(network.confirm.mock.calls[0][0]).toContain('if the drive comes back,');
    const three = studio([waiting('session_a', 1, { missing_folders: ['E:/a', 'F:/b', 'G:/c'] })], { yes: false });
    await three.catchUp.start();
    await three.press();
    expect(three.confirm.mock.calls[0][0]).toContain('if drives E:, F: and G: come back,');
  });

  it('marks no highlight and leaves the project unchanged', async () => {
    const s = studio([waiting('session_a', 1)]);
    await s.catchUp.start();
    await s.press();
    expect(s.demos[0].streaks[0].status).not.toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(s.onStatusChange).not.toHaveBeenCalled();
  });

  it('covers the waiting clips of a batch whose others were looked at, beside what came of those', async () => {
    const s = studio([waiting('session_a', 1, { blocks: [clip('session_a')], project_path: 'C:/p/m.dodstudio' }), waiting('session_b', 1)]);
    await s.catchUp.start(); // no readProject: the project can't be read
    expect(s.said()).toEqual([
      [expect.stringMatching(/1 more could not be checked\. Could not mark them/), 'error'],
      [expect.stringContaining('2 clips of 2 capture batches'), 'info', 0, stays],
    ]);
    await s.press();
    expect(s.forget.mock.calls).toEqual([['session_a'], ['session_b']]);
  });

  it('leaves them waiting on a no', async () => {
    const s = studio([waiting('session_a', 2)], { yes: false });
    await s.catchUp.start();
    await s.press();
    expect(s.forget).not.toHaveBeenCalled();
    expect(s.said()).toHaveLength(1);
  });

  it("forgets them while the marks of the batch's other clips aren't saved yet", async () => {
    const s = studio([waiting('session_a', 1, { blocks: [clip('session_a')] })]);
    await s.catchUp.start();
    s.disk.set('session_a', waiting('session_a', 1, { blocks: [clip('session_a')], earlier: 1 }));
    await s.press();
    expect(s.confirm).toHaveBeenCalledTimes(1);
    expect(s.forget.mock.calls).toEqual([['session_a']]);
    expect(s.toast).toHaveBeenLastCalledWith(expect.stringContaining('Forgot 1 clip'), 'info', expect.any(Number));
  });

  it('counts only the clips of the drive that is back', async () => {
    const s = studio([waiting('session_a', 1, { blocks: [clip('session_a')] })]);
    await s.catchUp.start();
    const late = { ...clip('session_a'), take_key: 'session_a/b1' };
    s.disk.set('session_a', waiting('session_a', 0, { blocks: [clip('session_a'), late], earlier: 1, missing_folders: [] }));
    await s.press();
    expect(s.said().map(([text]) => text)).toContain('The drive is connected again, so DoD Studio checked the clip instead of forgetting it.');
    expect(s.forget).not.toHaveBeenCalled();
  });

  it("says nothing more of a batch whose drive is still away when another's is back", async () => {
    const s = studio([waiting('session_a', 1, { blocks: [clip('session_a')] }), waiting('session_b', 1)]);
    await s.catchUp.start();
    s.disk.set('session_a', waiting('session_a', 1, { blocks: [clip('session_a')], earlier: 1 }));
    s.disk.set('session_b', waiting('session_b', 0, { blocks: [clip('session_b')], missing_folders: [] }));
    const before = s.said().length;
    await s.press();
    expect(s.said().slice(before).map(([text]) => text)).toEqual([
      'The drive is connected again, so DoD Studio checked the clip instead of forgetting it.',
      expect.stringContaining('1 of 1 clip is on disk.'),
      expect.stringMatching(/^1 clip of a capture batch/),
    ]);
  });

  it('checks the clips instead when the drive is back at the press, and says so', async () => {
    const s = studio([waiting('session_a', 1), waiting('session_b', 2)]);
    await s.catchUp.start();
    s.disk.set('session_a', waiting('session_a', 0, { blocks: [clip('session_a')], missing_folders: [] }));
    let pending;
    s.checkAgain.mockImplementationOnce(async () => { pending = isCatchUpPending(); return [...s.disk.values()]; });
    await s.press();
    // Its highlights must stay in the queue until they are marked.
    expect([pending, isCatchUpPending()]).toEqual([true, false]);
    expect(s.confirm).not.toHaveBeenCalled();
    expect(s.forget).not.toHaveBeenCalled();
    expect(s.demos[0].streaks[0].status).toBe(HIGHLIGHT_STATUS.CAPTURED);
    expect(s.said().slice(1)).toEqual([
      ['The drive is connected again, so DoD Studio checked the clip instead of forgetting it.', 'info', expect.any(Number)],
      [expect.stringContaining('1 of 1 clip is on disk. 1 highlight marked Captured.'), 'success'],
      [expect.stringMatching(/^2 clips of a capture batch/), 'info', 0, stays],
    ]);
  });

  it('checks the clips instead when the drive came back while it asked', async () => {
    const s = studio([waiting('session_a', 1)]);
    await s.catchUp.start();
    s.confirm.mockImplementationOnce(async () => {
      s.disk.set('session_a', waiting('session_a', 0, { blocks: [clip('session_a', false)], missing_folders: [] }));
      return true;
    });
    await s.press();
    expect(s.forget).not.toHaveBeenCalled();
    expect(s.said()[1][0]).toContain('instead of forgetting it');
    expect(s.offer).toHaveBeenCalledTimes(1); // not on the drive: missing like any other
  });

  it('offers the missing clips only once a running batch has ended', async () => {
    const demos = [{ path: 'a.dem', streaks: [highlight()] }, { path: 'b.dem', streaks: [{ ...highlight(), selected: true }] }];
    const ticks = () => demos.map((demo) => !!demo.streaks[0].selected);
    let busy = true;
    const startCapture = vi.fn(async () => {});
    const resumeIo = {
      confirm: vi.fn(async () => { expect(busy).toBe(false); return true; }), toast: vi.fn(), showHighlights: vi.fn(),
      wait: vi.fn(async () => {
        expect(ticks()).toEqual([false, true]); // the running batch's own
        busy = false;
      }),
    };
    const s = studio([waiting('session_a', 1)], { demos, offerFor: { startCapture, isCaptureBusy: () => busy, resumeIo } });
    await s.catchUp.start();
    s.disk.set('session_a', waiting('session_a', 0, { blocks: [clip('session_a', false)], missing_folders: [] }));
    await s.press();
    expect(resumeIo.wait).toHaveBeenCalledTimes(1);
    expect(ticks()).toEqual([true, false]);
    expect(startCapture).toHaveBeenCalledTimes(1);
  });

  it('says it is looking only while it looks', async () => {
    const s = studio([waiting('session_a', 1)], { yes: false });
    await s.catchUp.start();
    s.checkAgain.mockImplementationOnce(async () => {
      expect(s.toast).toHaveBeenLastCalledWith(LOOKING, 'info', 0, { sticky: true });
      expect(s.looking.remove).not.toHaveBeenCalled();
      return [...s.disk.values()];
    });
    s.confirm.mockImplementationOnce(async () => { expect(s.looking.remove).toHaveBeenCalled(); return false; });
    await s.press();
    expect(s.confirm).toHaveBeenCalledTimes(1);
  });

  it('says so, without asking, when none of them waits any more', async () => {
    const s = studio([waiting('session_a', 2)]);
    await s.catchUp.start();
    s.disk.clear();
    await s.press();
    expect(s.confirm).not.toHaveBeenCalled();
    expect(s.toast).toHaveBeenLastCalledWith(expect.stringMatching(/^Nothing to forget: /), 'info', expect.any(Number));
  });

  it('says why when some could not be forgotten, with the button for those alone', async () => {
    const s = studio([waiting('session_a', 2), waiting('session_b', 1), waiting('session_c', 3)]);
    s.forget.mockImplementationOnce(async () => { throw 'the disk is full'; });
    await s.catchUp.start();
    await s.press();
    expect(s.said().slice(1)).toEqual([
      [expect.stringContaining('Forgot 4 clips'), 'info', expect.any(Number)],
      ['2 clips were not forgotten: the disk is full', 'error', 0, stays],
    ]);
    await s.press();
    expect(s.confirm).toHaveBeenLastCalledWith(expect.any(String), expect.objectContaining({ title: 'Forget 2 clips?' }));
    expect(s.disk.size).toBe(0);
    expect(s.toast).toHaveBeenLastCalledWith(expect.stringContaining('Forgot 2 clips'), 'info', expect.any(Number));
  });

  it('forgets nothing when the drive could not be looked for', async () => {
    const s = studio([waiting('session_a', 2)]);
    await s.catchUp.start();
    s.checkAgain.mockRejectedValueOnce(new Error('no answer'));
    await s.press();
    expect(s.forget).not.toHaveBeenCalled();
    expect(s.looking.remove).toHaveBeenCalled();
    expect(s.toast).toHaveBeenLastCalledWith('2 clips were not forgotten: no answer', 'error', 0, stays);
  });

  it('counts only the clips it asked about when the look at the yes fails', async () => {
    const s = studio([waiting('session_a', 2), waiting('session_b', 1)]);
    await s.catchUp.start();
    s.disk.delete('session_b'); // settled by another window
    s.confirm.mockImplementationOnce(async () => {
      s.checkAgain.mockRejectedValueOnce(new Error('no answer'));
      return true;
    });
    await s.press();
    expect(s.toast).toHaveBeenLastCalledWith('2 clips were not forgotten: no answer', 'error', 0, stays);
    await s.press();
    expect(s.checkAgain.mock.calls[2]).toEqual([['session_a']]);
  });
});
