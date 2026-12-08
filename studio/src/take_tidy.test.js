import { describe, it, expect, vi } from 'vitest';
import {
  TIDY_STEP,
  progressLine,
  progressBar,
  shortName,
  confirmContent,
  noneFoundToast,
  resultToast,
  createTakeTidy,
} from './take_tidy.js';

const ROOT = 'G:\\captures';
const A = 'G:\\captures\\session_1\\dodstudio_chain_01_b0';
const B = 'G:\\captures\\session_1\\dodstudio_chain_01_b1';
const BROKEN = "G:\\captures\\session_2\\dodstudio_chain_01_b0: its dodstudio_take.json can't be read by this version of Studio, so it was left alone";

function setUp({ picked = ROOT, found = { folders: [A, B], left_alone: [], folders_checked: 5 }, confirmed = true, result, findError, tidyError } = {}) {
  const io = {
    pickFolder: vi.fn(async () => picked),
    find: vi.fn(async () => { if (findError) throw findError; return found; }),
    tidy: vi.fn(async () => { if (tidyError) throw tidyError; return result || { removed: 2, sessions_removed: 1, records_kept: 2, failed: [], left_alone: [] }; }),
    cancel: vi.fn(),
    onLookingChange: vi.fn(),
    confirm: vi.fn(async () => confirmed),
    toast: vi.fn(),
    showProgress: vi.fn(),
    onBusyChange: vi.fn(),
    listen: vi.fn(),
  };
  return { io, takeTidy: createTakeTidy(io) };
}

describe('Tidy Take Folders: what it shows (#1527)', () => {
  it('says which step it is on, the bar sliding while it looks', () => {
    expect(progressLine(TIDY_STEP.LOOKING, 40, 0)).toContain('40 folders looked in');
    expect(noneFoundToast({ folders: [], left_alone: [], folders_checked: 1 }).message).toContain('(1 folder looked in)');
    expect(progressLine(TIDY_STEP.TIDYING, 3, 10)).toBe('Tidying take folders: 3 of 10');
    expect(progressBar(TIDY_STEP.LOOKING, 40, 0)).toEqual({ pct: 0, indeterminate: true });
    expect(progressBar(TIDY_STEP.TIDYING, 3, 10)).toEqual({ pct: 30, indeterminate: false });
  });

  it('names each folder by its session and block', () => {
    expect(shortName(A)).toBe('session_1\\dodstudio_chain_01_b0');
    expect(shortName('G:/a/b/c')).toBe('b\\c');
  });

  it('the confirm lists every folder that goes, then every one left alone and why', () => {
    const content = confirmContent({ folders: [A, B], left_alone: [BROKEN], records_folder: 'C:\\AppData\\dod-studio\\take_records' }, ROOT);
    expect(content.title).toBe('Tidy 2 Take Folders');
    expect(content.message).toContain(`These 2 folders in ${ROOT}`);
    expect(content.message).toContain("record (render history, capture rate) is kept in Studio's app data (C:\\AppData\\dod-studio\\take_records)");
    expect(content.details.map((d) => d.secondary)).toEqual([A, B, BROKEN]);
    expect(content.details[2].primary).toBe('Left alone');
    expect(content.footer).toContain('1 more folder is left alone');
    expect(content.destructive).toBe(true);
  });

  it('nothing to tidy says so, with why when some were left alone', () => {
    expect(noneFoundToast({ folders: [], left_alone: [], folders_checked: 7 }))
      .toEqual({ message: 'No take folder holds only dodstudio_take.json (7 folders looked in).', level: 'info' });
    const some = noneFoundToast({ folders: [], left_alone: [BROKEN], folders_checked: 7 });
    expect(some.level).toBe('warning');
    expect(some.message).toContain(BROKEN);
  });

  it('the result toast counts what went, or names the first failure', () => {
    expect(resultToast({ removed: 2, sessions_removed: 1, failed: [] }).message)
      .toBe("Tidied 2 take folders and 1 emptied folder above them; their records are kept in Studio's app data.");
    const failed = resultToast({ removed: 1, sessions_removed: 0, failed: ['open elsewhere'] });
    expect(failed.level).toBe('error');
    expect(failed.message).toBe('1 take folder not tidied (1 tidied): open elsewhere');
  });

  it('folders left alone on purpose are a warning, not a failure', () => {
    const toast = resultToast({ removed: 1, sessions_removed: 0, failed: [], left_alone: ['planned batch'] });
    expect(toast.level).toBe('warning');
    expect(toast.message).toContain('1 left alone: planned batch');
  });
});

describe('Tidy Take Folders: the click flow (#1527)', () => {
  it('looks, confirms, then tidies exactly the folders it found', async () => {
    const { io, takeTidy } = setUp();
    await takeTidy.run();
    expect(io.find).toHaveBeenCalledWith(ROOT);
    expect(io.confirm).toHaveBeenCalledTimes(1);
    expect(io.tidy).toHaveBeenCalledWith(ROOT, [A, B]);
    expect(io.toast.mock.calls[0][1]).toBe('success');
    expect(io.onBusyChange.mock.calls).toEqual([[true], [false]]);
    expect(io.showProgress).toHaveBeenLastCalledWith(null);
  });

  it('a cancelled pick does nothing', async () => {
    const { io, takeTidy } = setUp({ picked: null });
    await takeTidy.run();
    expect(io.find).not.toHaveBeenCalled();
    expect(io.onBusyChange).toHaveBeenLastCalledWith(false);
  });

  it('saying no at the confirm tidies nothing', async () => {
    const { io, takeTidy } = setUp({ confirmed: false });
    await takeTidy.run();
    expect(io.tidy).not.toHaveBeenCalled();
    expect(io.toast).not.toHaveBeenCalled();
  });

  it('nothing found never asks and never tidies', async () => {
    const { io, takeTidy } = setUp({ found: { folders: [], left_alone: [], folders_checked: 1 } });
    await takeTidy.run();
    expect(io.confirm).not.toHaveBeenCalled();
    expect(io.tidy).not.toHaveBeenCalled();
    expect(io.toast.mock.calls[0][1]).toBe('info');
  });

  it('a refusal (a capture running) is toasted and the button comes back', async () => {
    const { io, takeTidy } = setUp({ tidyError: 'A capture is running' });
    await takeTidy.run();
    expect(io.toast).toHaveBeenCalledWith("Couldn't tidy take folders: A capture is running", 'error', 8000);
    expect(io.onBusyChange).toHaveBeenLastCalledWith(false);
    expect(takeTidy.isRunning()).toBe(false);
  });

  it('a second click while one runs starts nothing', async () => {
    let release;
    const { io, takeTidy } = setUp();
    io.pickFolder.mockImplementation(() => new Promise((r) => { release = () => r(ROOT); }));
    const first = takeTidy.run();
    await takeTidy.run();
    expect(io.pickFolder).toHaveBeenCalledTimes(1);
    release();
    await first;
  });

  it('progress events paint only while it runs', async () => {
    const { io, takeTidy } = setUp();
    const handler = io.listen.mock.calls[0][1];
    handler({ payload: { step: 'tidying', done: 1, total: 2 } });
    expect(io.showProgress).not.toHaveBeenCalled();
    io.find.mockImplementation(async () => {
      handler({ payload: { step: 'looking', done: 9, total: 0 } });
      return { folders: [A], left_alone: [], folders_checked: 9 };
    });
    await takeTidy.run();
    expect(io.showProgress).toHaveBeenCalledWith({ step: 'looking', done: 9, total: 0 });
  });

  it('a refusal from the look (a capture may be running) toasts and never asks', async () => {
    const { io, takeTidy } = setUp({ findError: 'A capture may be running' });
    await takeTidy.run();
    expect(io.confirm).not.toHaveBeenCalled();
    expect(io.tidy).not.toHaveBeenCalled();
    expect(io.toast).toHaveBeenCalledWith("Couldn't tidy take folders: A capture may be running", 'error', 8000);
  });

  it('Cancel stops the look; a cancelled look asks nothing and says so', async () => {
    const { io, takeTidy } = setUp({ found: { folders: [], left_alone: [], folders_checked: 3, cancelled: true } });
    let finishLook;
    io.find.mockImplementation(() => new Promise((r) => { finishLook = r; }));
    const running = takeTidy.run();
    await vi.waitFor(() => expect(io.find).toHaveBeenCalled());
    expect(io.onLookingChange).toHaveBeenLastCalledWith(true);
    takeTidy.cancelLook();
    expect(io.cancel).toHaveBeenCalledTimes(1);
    finishLook({ folders: [], left_alone: [], folders_checked: 3, cancelled: true });
    await running;
    expect(io.confirm).not.toHaveBeenCalled();
    expect(io.toast).toHaveBeenCalledWith('Stopped looking for take folders. Nothing was changed.', 'info');
    expect(io.onLookingChange).toHaveBeenLastCalledWith(false);
  });

  it('Cancel does nothing once the look has answered', async () => {
    const { io, takeTidy } = setUp();
    io.confirm.mockImplementation(async () => { takeTidy.cancelLook(); return true; });
    await takeTidy.run();
    expect(io.cancel).not.toHaveBeenCalled();
  });

  it('a late looking event after the look answered never repaints the bar', async () => {
    const { io, takeTidy } = setUp();
    const handler = io.listen.mock.calls[0][1];
    io.confirm.mockImplementation(async () => {
      io.showProgress.mockClear();
      handler({ payload: { step: 'looking', done: 9, total: 0 } });
      return true;
    });
    await takeTidy.run();
    expect(io.showProgress).not.toHaveBeenCalledWith({ step: 'looking', done: 9, total: 0 });
  });
});
