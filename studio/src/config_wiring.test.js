// The start-up look for an OBS recording left running (config_wiring.js) asks
// whatever Configuration's capture mode is: the batch that left it may have
// been a project's (#1085). A capture mode's own settings show for the open
// project's mode too.

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({
  obsCheckOrphan: vi.fn(), obsRecoverOrphan: vi.fn(async () => ''), logFrontendEvent: vi.fn(), setProjectFolders: vi.fn(async () => {}),
}));
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: vi.fn(async () => true) }));
vi.mock('./capture_pane.js', () => ({}));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./new_ui_switch.js', () => ({ isNewUiShown: () => false }));

/** The groups of settings that show for some capture modes only. */
const GROUPS = {
  codec: '#capture-codec-group', fps: '#capture-fps-group', agr: '#agr-fps-group', obs: '#obs-settings-group',
};
const page = Object.fromEntries(Object.values(GROUPS).map((selector) => [selector, { style: { display: '' } }]));
page['#config-capture-mode'] = { value: 'frame_sequence' };
globalThis.document = { querySelector: (selector) => page[selector] ?? null, querySelectorAll: () => [] };

const { applyCaptureModeUI, checkObsOrphanOnStartup } = await import('./config_wiring.js');
const { createProjectSettings } = await import('./project_settings.js');
const { obsCheckOrphan, obsRecoverOrphan } = await import('./ipc_bridge.js');

beforeEach(() => vi.mocked(obsRecoverOrphan).mockClear());

describe('checkObsOrphanOnStartup', () => {
  it('offers to stop our recording with Configuration on another capture mode', async () => {
    vi.mocked(obsCheckOrphan).mockResolvedValue({ recording: true, ours: true, directory: 'E:/own/session' });
    await checkObsOrphanOnStartup();
    expect(obsRecoverOrphan).toHaveBeenCalledTimes(1);
  });

  it('leaves alone a recording that is not ours, and OBS not running', async () => {
    vi.mocked(obsCheckOrphan).mockResolvedValue({ recording: true, ours: false, directory: 'C:/stream' });
    await checkObsOrphanOnStartup();
    vi.mocked(obsCheckOrphan).mockResolvedValue({ reachable: false, recording: false, ours: false });
    await checkObsOrphanOnStartup();
    expect(obsRecoverOrphan).not.toHaveBeenCalled();
  });
});

describe('applyCaptureModeUI', () => {
  const shown = () => {
    applyCaptureModeUI();
    return Object.keys(GROUPS).filter((name) => page[GROUPS[name]].style.display !== 'none');
  };
  const session = createProjectSettings({ markDirty: () => {} });
  afterEach(() => {
    session.clear();
    page['#config-capture-mode'].value = 'frame_sequence';
  });

  it.each([
    ['frame_sequence', ['fps']],
    ['direct_to_video', ['codec', 'fps']],
    ['agr', ['agr']],
    ['obs', ['obs']],
  ])('with no project open, %s shows its own settings alone', (mode, groups) => {
    page['#config-capture-mode'].value = mode;
    expect(shown()).toEqual(groups);
  });

  it("shows OBS's settings for a project that captures with OBS, whatever Configuration's mode is", () => {
    session.setBlock({ picture: { captureMode: 'obs' } });
    expect(shown()).toEqual(['fps', 'obs']);
  });
});
