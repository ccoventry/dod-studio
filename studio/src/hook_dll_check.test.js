import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';

const hookDllMissing = vi.fn();
const watchHookDllMissing = vi.fn();
const previewHookDllMissing = vi.fn();
const reviewHookDllMissing = vi.fn();
vi.mock('./ipc_bridge.js', () => ({ hookDllMissing, watchHookDllMissing, previewHookDllMissing, reviewHookDllMissing }));

const { hookDllRefusal, watchHookDllRefusal, previewHookDllRefusal, reviewHookDllRefusal } = await import('./hook_dll_check.js');

const TEXT = "DoD Studio's hook DLL, dodstudio_goldsrc_hooks.dll, isn't in C:/Studio/goldsrc-hooks, ...";

/** A page whose Configuration paths are `values`, keyed by selector. */
function page(values) {
  globalThis.document = { querySelector: (sel) => (sel in values ? { value: values[sel] } : null) };
}

describe('the hook DLL check Start Capture Batch, Test Capture and the OBS test make first (#2409)', () => {
  beforeEach(() => { hookDllMissing.mockReset(); watchHookDllMissing.mockReset(); previewHookDllMissing.mockReset(); reviewHookDllMissing.mockReset(); });
  afterEach(() => { delete globalThis.document; });

  it("asks with Configuration's paths, trimmed, as batchSettingsPayload reads them", async () => {
    page({ '#hlae-path-input': ' C:/HLAE/HLAE.exe ', '#goldsrc-hooks-dll-path-input': ' D:/builds/hooks.dll ' });
    hookDllMissing.mockResolvedValue(TEXT);
    expect(await hookDllRefusal()).toBe(TEXT);
    expect(hookDllMissing).toHaveBeenCalledWith('C:/HLAE/HLAE.exe', 'D:/builds/hooks.dll');
  });

  it('sends no override when the box is blank', async () => {
    page({ '#hlae-path-input': 'C:/HLAE/HLAE.exe', '#goldsrc-hooks-dll-path-input': '  ' });
    hookDllMissing.mockResolvedValue(null);
    expect(await hookDllRefusal()).toBeNull();
    expect(hookDllMissing).toHaveBeenCalledWith('C:/HLAE/HLAE.exe', null);
  });

  it("asks with a built payload's paths when it is given one", async () => {
    hookDllMissing.mockResolvedValue(TEXT);
    expect(await hookDllRefusal({ hlae_path: 'C:/HLAE/HLAE.exe', goldsrc_hooks_dll_path: null })).toBe(TEXT);
    expect(hookDllMissing).toHaveBeenCalledWith('C:/HLAE/HLAE.exe', null);
  });

  it('lets the batch go on when the check itself fails or answers nothing', async () => {
    hookDllMissing.mockResolvedValue(undefined);
    expect(await hookDllRefusal({ hlae_path: 'x' })).toBeNull();
  });

  it("asks Watch in Game's own check, worded for a watch, with the same paths", async () => {
    page({ '#hlae-path-input': ' C:/HLAE/HLAE.exe ', '#goldsrc-hooks-dll-path-input': '' });
    watchHookDllMissing.mockResolvedValue(TEXT);
    expect(await watchHookDllRefusal()).toBe(TEXT);
    expect(watchHookDllMissing).toHaveBeenCalledWith('C:/HLAE/HLAE.exe', null);
    expect(hookDllMissing).not.toHaveBeenCalled();
    watchHookDllMissing.mockResolvedValue(null);
    expect(await watchHookDllRefusal()).toBeNull();
  });

  it("asks Launch Preview's own check, worded for a preview, with the same paths", async () => {
    page({ '#hlae-path-input': ' C:/HLAE/HLAE.exe ', '#goldsrc-hooks-dll-path-input': ' D:/hooks/x.dll ' });
    previewHookDllMissing.mockResolvedValue(TEXT);
    expect(await previewHookDllRefusal()).toBe(TEXT);
    expect(previewHookDllMissing).toHaveBeenCalledWith('C:/HLAE/HLAE.exe', 'D:/hooks/x.dll');
    expect(hookDllMissing).not.toHaveBeenCalled();
    expect(watchHookDllMissing).not.toHaveBeenCalled();
    previewHookDllMissing.mockResolvedValue(null);
    expect(await previewHookDllRefusal()).toBeNull();
  });

  it("asks Review's own check, worded for a review, with the same paths (#2273)", async () => {
    page({ '#hlae-path-input': ' C:/HLAE/HLAE.exe ', '#goldsrc-hooks-dll-path-input': ' D:/hooks/x.dll ' });
    reviewHookDllMissing.mockResolvedValue(TEXT);
    expect(await reviewHookDllRefusal()).toBe(TEXT);
    expect(reviewHookDllMissing).toHaveBeenCalledWith('C:/HLAE/HLAE.exe', 'D:/hooks/x.dll');
    expect(hookDllMissing).not.toHaveBeenCalled();
    reviewHookDllMissing.mockResolvedValue(null);
    expect(await reviewHookDllRefusal()).toBeNull();
  });
});

// capture_pane.js and watch_in_game.js need the whole app to load, so where
// they call the check is read from their source, as batch_serial.test.js does.
const source = (file) => readFileSync(new URL(file, import.meta.url), 'utf8');

/** `body`'s index of each of `calls`, failing on one it doesn't have. */
function positions(body, calls) {
  return calls.map((call) => {
    const at = body.indexOf(call);
    expect(at, call).toBeGreaterThan(-1);
    return at;
  });
}

describe('the check comes before every slow step (#2409)', () => {
  it('Start Capture Batch: before the OBS and disk checks, the Drive copy, Repair first, Force Relaunch and the batch', () => {
    const src = source('./capture_pane.js');
    const body = src.slice(src.indexOf('const runChecksAndStart'));
    const [check, ...later] = positions(body, [
      'await hookDllRefusal()',
      'await obsAndDiskReady()',
      'pickedDemosPresent(',
      'confirmCutOffDemos(',
      'closeGameWithOtherSettings(',
      'runningGameForBatch(',
      'startCaptureBatch(',
    ]);
    later.forEach((at) => expect(check).toBeLessThan(at));
    expect(body).toMatch(/if \(noHookDll\) return stopWith\(noHookDll\);/);
  });

  // watch_in_game.test.js clicks both for real; this pins where canTry asks.
  it('Test Capture and Watch in Game: in canTry, before the Google Drive question and copy', () => {
    const src = source('./watch_in_game.js');
    const body = src.slice(src.indexOf('const canTry = '));
    const [check, drive] = positions(body, ['await firstCheck()', 'offerLocalCopies(']);
    expect(check).toBeLessThan(drive);
    expect(body).toMatch(/goOn = !stop && \(await offerLocalCopies\(/);
    expect(src).toContain('canTry(demo, streak, testNoHookDll)');
    expect(src).toContain('canTry(demo, streak, watchNoHookDll)');
  });
});
