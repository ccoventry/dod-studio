// The start-up look for an OBS recording left running (config_wiring.js) asks
// whatever Configuration's capture mode is: the batch that left it may have
// been a project's (#1085).

import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ obsCheckOrphan: vi.fn(), obsRecoverOrphan: vi.fn(async () => '') }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ confirm: vi.fn(async () => true) }));
vi.mock('./capture_pane.js', () => ({}));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

globalThis.document = {
  querySelector: (selector) => (selector === '#config-capture-mode' ? { value: 'frame_sequence' } : null),
};

const { checkObsOrphanOnStartup } = await import('./config_wiring.js');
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
