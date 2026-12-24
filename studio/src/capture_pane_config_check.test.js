// The config checks and the setting values view weigh the commands and rate a
// batch would run with: the open project's over the form's (#1085).

import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', async (original) => ({
  ...Object.fromEntries(Object.keys(await original()).map((name) => [name, vi.fn(async () => null)])),
}));

const FIELDS = { '#config-capture-fps': { value: '300' }, '#hl-path-input': { value: 'D:/hl/hl.exe' } };
globalThis.window = { addEventListener() {} };
globalThis.document = { addEventListener() {}, querySelector: (selector) => FIELDS[selector] || null, querySelectorAll: () => [], getElementById: () => null };

const { configCheckRequest, hydrateCommandsState } = await import('./capture_pane.js');
const { createProjectSettings } = await import('./project_settings.js');

const session = createProjectSettings({ markDirty: () => {} });

beforeEach(() => {
  session.clear();
  hydrateCommandsState(['mirv_fov 90', ' '], [{ command: 'hud_draw 1', relation: 'After', offset_seconds: 3 }]);
});

describe('configCheckRequest', () => {
  it("takes the form's lists and rate with no project open", () => {
    expect(configCheckRequest()).toMatchObject({
      gamePath: 'D:/hl/hl.exe',
      initCommands: ['mirv_fov 90'],
      customCommands: [{ command: 'hud_draw 1', relation: 'After', offset_seconds: 3 }],
      context: { captureFps: 300 },
    });
  });

  it("takes the open project's where it sets them", () => {
    session.setBlock({
      picture: { captureFps: 120 },
      clipSettings: { initCommands: ['mirv_fov 100'], customCommands: [{ command: 'hud_draw 0', relation: 'Before', offset_seconds: 6 }] },
    });
    expect(configCheckRequest()).toMatchObject({
      initCommands: ['mirv_fov 100'],
      customCommands: [{ command: 'hud_draw 0', relation: 'Before', offset_seconds: 6 }],
      context: { captureFps: 120 },
    });
  });
});
