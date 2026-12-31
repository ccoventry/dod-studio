// Start's checks read the capture mode, size and OBS rate the batch will use
// (#1085): the open project's over Configuration's.

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({
  logFrontendEvent: vi.fn(),
  setProjectFolders: vi.fn(async () => {}),
  renameProject: vi.fn(async () => {}),
  keepProjectSettingsSnapshot: vi.fn(),
  getAppVersion: vi.fn(async () => '0.12.0'),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

const { captureModeInEffect, finishAfterBatchInEffect, obsSizeAndRateInEffect, captureSettingsInEffect, stopTrailInEffect } = await import('./capture_in_effect.js');
const { createProjectSettings, onSettingsInEffectChange } = await import('./project_settings.js');

/** Configuration's fields, as Start's checks find them. */
const FIELDS = {
  '#config-capture-mode': 'obs',
  '#config-res-width': '1920',
  '#config-res-height': '1080',
  '#config-obs-capture-fps': '60',
};

let session;
beforeEach(() => {
  globalThis.document = { querySelector: (selector) => (selector in FIELDS ? { value: FIELDS[selector] } : null) };
  session = createProjectSettings({ markDirty: () => {} });
});
afterEach(() => {
  session.clear();
  delete globalThis.document;
});

describe('with no project open', () => {
  it("reads Configuration's fields", () => {
    expect(captureModeInEffect()).toBe('obs');
    expect(obsSizeAndRateInEffect()).toEqual({ gameWidth: 1920, gameHeight: 1080, obsCaptureFps: 60 });
  });

  it("uses each caller's own stand-in for a blank rate, lead and trail", () => {
    expect(captureSettingsInEffect({ fallbackFps: 300, fallbackLead: 0 }))
      .toMatchObject({ capture_fps: 300, record_start_lead: 0, record_stop_trail: 0, agr_fps: 0 });
    expect(captureSettingsInEffect({ fallbackFps: 120 }))
      .toMatchObject({ capture_fps: 120, record_start_lead: 5, record_stop_trail: 5 });
  });
});

describe('with a project whose settings differ from Configuration', () => {
  it("reads the project's mode, so Start's OBS pre-flight follows the batch", () => {
    session.setBlock({ picture: { captureMode: 'frame_sequence' } });
    expect(captureModeInEffect()).toBe('frame_sequence');
  });

  it("sets OBS up at the project's size and rate", () => {
    session.setBlock({ picture: { width: 2560, height: 1440, obsCaptureFps: 120 } });
    expect(obsSizeAndRateInEffect()).toEqual({ gameWidth: 2560, gameHeight: 1440, obsCaptureFps: 120 });
  });

  it("puts the project's commands, folders and Stop Trail over the form's (Watch in Game's hints, the damage warning)", () => {
    session.setBlock({ clipLength: { afterSeconds: 9 }, clipSettings: { initCommands: ['mirv_matte_xray 1'] } });
    const own = captureSettingsInEffect({ fallbackFps: 120, init_commands: ['cl_righthand 1'], target_drives: ['E:/caps'] });
    expect(own).toMatchObject({ record_stop_trail: 9, init_commands: ['mirv_matte_xray 1'], target_drives: ['E:/caps'] });
    expect(stopTrailInEffect()).toBe(9);
  });

  it("goes by the project's own finish step, whichever way Configuration is set", () => {
    session.setBlock({ picture: { finished: { enabled: true } } });
    expect(finishAfterBatchInEffect()).toBe(true);
    session.setBlock({ picture: { finished: { enabled: false } } });
    globalThis.document = { querySelector: () => ({ value: 'finish' }) };
    expect(finishAfterBatchInEffect()).toBe(false);
    session.clear();
    expect(finishAfterBatchInEffect()).toBe(true);
  });

  it('says so when a project opens and when it closes, so what is drawn from them follows', async () => {
    const seen = [];
    const stop = onSettingsInEffectChange(() => seen.push(captureModeInEffect()));
    await session.open({ picture: { captureMode: 'agr' } }, 'D:/p/movie.dodstudio');
    session.clear();
    stop();
    expect(seen).toEqual(['agr', 'obs']);
  });
});
