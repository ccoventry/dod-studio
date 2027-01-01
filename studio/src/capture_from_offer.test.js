// Start Capture Batch's click as Studio itself presses it (startCaptureFromOffer), for the
// clips an old batch never got to: past a greyed-out Start, so never with a batch on.
import { describe, it, expect, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => undefined) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() })); // the click's checks end at "no hl.exe set"
const precheck = { begin: vi.fn(), stop: vi.fn(), step: vi.fn(), isChecking: () => false };
vi.mock('./capture_precheck.js', () => ({ createCapturePrecheck: () => precheck }));

const button = (disabled) => ({ disabled, addEventListener() {}, classList: { add() {}, remove() {}, toggle() {} } });
const page = {
  '#start-capture-btn': button(false), '#cancel-batch-btn': button(true),
  '#init-commands-list': { appendChild() {} }, '#custom-commands-list': { appendChild() {} },
};
globalThis.document = { querySelector: (selector) => page[selector] ?? null, querySelectorAll: () => [], getElementById: () => null, addEventListener() {} };
globalThis.window = { addEventListener() {} };

const { initCaptureUI, startCaptureFromOffer, isCaptureBusy } = await import('./capture_pane.js');

describe('startCaptureFromOffer', () => {
  it('runs the click, but not while a batch runs', async () => {
    initCaptureUI(() => ({ scanPaths: [], targetDrives: [], currentScannedDemos: [] }));

    page['#cancel-batch-btn'].disabled = false; // a batch was handed over
    expect(isCaptureBusy()).toBe(true);
    await startCaptureFromOffer();
    expect(precheck.begin).not.toHaveBeenCalled();

    page['#cancel-batch-btn'].disabled = true;
    expect(isCaptureBusy()).toBe(false);
    await startCaptureFromOffer();
    expect(precheck.begin).toHaveBeenCalledTimes(1);
  });
});
