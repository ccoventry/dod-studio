// The roll check weighs what a batch would run with: the open project's lead,
// trail and Scheduled Commands over Configuration's (#1085).

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({
  getRollFloors: vi.fn(async () => null),
  logFrontendEvent: vi.fn(),
  setProjectFolders: vi.fn(async () => {}),
  renameProject: vi.fn(async () => {}),
}));

const FIELDS = {
  '#roll-floor-banner': {},
  '#config-pre-roll': { value: '5' },
  '#config-post-roll': { value: '1' },
  '#config-record-start-lead': { value: '5' },
  '#config-record-stop-trail': { value: '4' },
};
globalThis.document = { querySelector: (selector) => FIELDS[selector] || null };

const { initRollFloors, refreshRollFloors } = await import('./roll_floors.js');
const { createProjectSettings } = await import('./project_settings.js');
const { getRollFloors } = await import('./ipc_bridge.js');

// As getCommandsState() gives them.
const formCommands = [{ command: 'mirv_fov 90', relation: 'After', offset_seconds: 3 }];
const asked = () => vi.mocked(getRollFloors).mock.calls.at(-1)[0];

let session;
beforeEach(() => {
  Object.values(FIELDS).forEach((el) => { el.addEventListener = () => {}; });
  session = createProjectSettings({ markDirty: () => {} });
  initRollFloors(() => formCommands);
});
afterEach(() => session.clear());

describe('refreshRollFloors', () => {
  it("asks with Configuration's values, each command at its own offset", async () => {
    await refreshRollFloors();
    expect(asked()).toMatchObject({ preRoll: 5, postRoll: 1, recordStartLead: 5, recordStopTrail: 4, customCommands: formCommands });
  });

  it("asks with the open project's lead, trail and commands", async () => {
    const own = [{ command: 'hud_draw 0', relation: 'Before', offset_seconds: 6 }];
    session.setBlock({ clipLength: { beforeSeconds: 2, afterSeconds: 9 }, clipSettings: { customCommands: own } });
    await refreshRollFloors();
    expect(asked()).toMatchObject({ preRoll: 5, recordStartLead: 2, recordStopTrail: 9, customCommands: own });
  });
});
