import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', async (importOriginal) => ({
  ...(await importOriginal()),
  saveSettings: vi.fn(async () => {}),
  logFrontendEvent: vi.fn(),
}));

// The modules settings_sync.js imports register listeners at import time.
vi.stubGlobal('window', { addEventListener() {}, __TAURI_INTERNALS__: { invoke: async () => null, transformCallback: () => 0 } });
vi.stubGlobal('document', { querySelector: () => null, querySelectorAll: () => [], addEventListener() {} });

const { saveSettings, logFrontendEvent } = await import('./ipc_bridge.js');
const { createSettingsSync } = await import('./settings_sync.js');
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

  it('saves nothing, so the blank form never replaces the file, and logs why', async () => {
    const sync = createSettingsSync({ getState: () => ({}), currentCaptureMode: () => 'frame_sequence' });
    sync.settingsLoadFailed();
    await sync.persistAppSettings();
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
