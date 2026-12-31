import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', async (importOriginal) => ({
  ...(await importOriginal()),
  saveSettings: vi.fn(async () => {}),
  logFrontendEvent: vi.fn(),
}));
vi.mock('./toast.js', async (importOriginal) => ({ ...(await importOriginal()), showToast: vi.fn() }));

// The modules settings_sync.js imports register listeners at import time.
vi.stubGlobal('window', { addEventListener() {}, __TAURI_INTERNALS__: { invoke: async () => null, transformCallback: () => 0 } });
vi.stubGlobal('document', { querySelector: () => null, querySelectorAll: () => [], addEventListener() {} });

const { saveSettings, logFrontendEvent } = await import('./ipc_bridge.js');
const { showToast } = await import('./toast.js');
const { createSettingsSync, applySettingsToForm } = await import('./settings_sync.js');
const { createProjectSettings } = await import('./project_settings.js');
const { STRINGS } = await import('./strings.js');

describe('persistAppSettings after a failed startup load (#1820 review)', () => {
  it('saves when the load worked (the form stands in with nothing on it here)', async () => {
    const sync = createSettingsSync({ getState: () => ({}), currentCaptureMode: () => 'frame_sequence' });
    await sync.persistAppSettings();
    expect(saveSettings).toHaveBeenCalledTimes(1);
    // No checkbox: the flush is off, as a fresh install's backend has it (#1820).
    expect(saveSettings.mock.calls[0][0].decal_flush).toBe(false);
    saveSettings.mockClear();
  });

  it('answers that a save failed without rejecting, so the close guard can keep Studio open (#2012)', async () => {
    const sync = createSettingsSync({ getState: () => ({}), currentCaptureMode: () => 'frame_sequence' });
    saveSettings.mockRejectedValueOnce('Access is denied. (os error 5)');
    await expect(sync.persistAppSettings()).resolves.toEqual({ failed: true, error: 'Access is denied. (os error 5)' });
    saveSettings.mockClear();
  });

  it('answers that a save worked', async () => {
    const sync = createSettingsSync({ getState: () => ({}), currentCaptureMode: () => 'frame_sequence' });
    await expect(sync.persistAppSettings()).resolves.toEqual({ failed: false });
    saveSettings.mockClear();
  });

  it('saves nothing, so the blank form never replaces the file, and logs why', async () => {
    const sync = createSettingsSync({ getState: () => ({}), currentCaptureMode: () => 'frame_sequence' });
    sync.settingsLoadFailed();
    await expect(sync.persistAppSettings()).resolves.toEqual({ failed: false });
    expect(saveSettings).not.toHaveBeenCalled();
    expect(logFrontendEvent).toHaveBeenCalledWith(STRINGS.IPC.SETTINGS_SAVE_SKIPPED);
  });

  it("gives a project nothing to copy: the blank form never becomes its own settings (#1085)", async () => {
    const sync = createSettingsSync({ getState: () => ({}), currentCaptureMode: () => 'frame_sequence' });
    const project = createProjectSettings({ markDirty: () => {} });
    sync.settingsLoadFailed();
    expect(await project.open(undefined, 'D:/p/old.dodstudio')).toEqual({ copied: false, snapshotTakenAt: null });
    expect(project.toSave()).toBeUndefined();
    project.clear();
  });
});

describe('Max Concurrent Renders, which a running batch follows', () => {
  it('an empty Max Concurrent Renders box saves the last number', async () => {
    const box = { value: '6' };
    vi.stubGlobal('document', { ...document, querySelector: (s) => (s === '#render-max-concurrent-input' ? box : null) });
    const sync = createSettingsSync({ getState: () => ({}), currentCaptureMode: () => 'frame_sequence' });
    const saved = async (typed) => {
      box.value = typed;
      saveSettings.mockClear();
      await sync.persistAppSettings();
      return saveSettings.mock.calls[0][0].render_max_concurrent;
    };
    expect(await saved('1')).toBe(1);
    expect(await saved('')).toBe(1);
    expect(await saved('0')).toBe(1);
    expect(await saved('3')).toBe(3);
    expect(await saved('')).toBe(3);
    // As loaded, when emptying the box is the session's first edit.
    applySettingsToForm({ render_max_concurrent: 5 }, { refreshHlaeFfmpegStatus() {}, applyCaptureModeUI() {} });
    expect(box.value).toBe(5);
    expect(await saved('')).toBe(5);
    saveSettings.mockClear();
  });
});

describe('persistAppSettings after the form could not be filled (#2445)', () => {
  const failedFill = (before = () => {}) => {
    vi.clearAllMocks();
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    const sync = createSettingsSync({ getState: () => ({}), currentCaptureMode: () => 'frame_sequence' });
    before(sync);
    sync.settingsFillFailed(new Error('bad commands'));
    expect(consoleError).toHaveBeenCalledTimes(1);
    consoleError.mockRestore();
    return sync;
  };

  it('saves nothing, and says so in a toast that stays and in the log', async () => {
    const sync = failedFill();
    expect(showToast).toHaveBeenCalledExactlyOnceWith(STRINGS.IPC.SETTINGS_FILL_FAILED, 'error', 0, { sticky: true });
    expect(logFrontendEvent.mock.calls[0][0]).toContain('bad commands');
    await expect(sync.persistAppSettings()).resolves.toEqual({ failed: false });
    expect(saveSettings).not.toHaveBeenCalled();
  });

  it('adds no second toast after a failed read, which getSettings has already shown', async () => {
    const sync = failedFill((s) => s.settingsLoadFailed());
    expect(showToast).not.toHaveBeenCalled();
    await sync.persistAppSettings();
    expect(saveSettings).not.toHaveBeenCalled();
  });
});
