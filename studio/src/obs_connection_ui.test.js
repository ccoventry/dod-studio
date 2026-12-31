// The OBS check's row under Configuration, and the toast after a batch that
// could not put OBS back.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const obsTestConnection = vi.fn();
vi.mock('./ipc_bridge.js', async (original) => ({ ...(await original()), obsTestConnection }));
const { runObsConnectionTest, startObsWarnings } = await import('./obs_connection_ui.js');
const { isObsConnected } = await import('./obs_status.js');

const REPORT = {
  connected: true, obs_version: '33.0.0', websocket_version: '5', missing_requests: [],
  current_profile: 'Mine', current_scene: 'Live', canvas: '1920x1080', output: '1920x1080', fps: 60,
  record_directory: 'D:\\videos', warnings: ['OBS canvas is 1920x1080'],
};

const status = { style: {}, textContent: '' };
beforeEach(() => {
  vi.stubGlobal('document', { querySelector: (id) => (id === '#obs-status' ? status : null) });
  obsTestConnection.mockReset().mockResolvedValue(REPORT);
});
afterEach(() => vi.unstubAllGlobals());

describe('the OBS check', () => {
  it('sets OBS up for Test Connection, and says what clips record with', async () => {
    await runObsConnectionTest();
    expect(obsTestConnection.mock.calls[0][0].setUp).toBe(true);
    expect(status.textContent).toContain('1920x1080');
    expect(status.textContent).toContain('OBS canvas is');
  });

  it('says that another use has OBS, judges nothing, and still counts OBS as reachable', async () => {
    obsTestConnection.mockResolvedValue({ ...REPORT, error: 'DoD Studio is still using this OBS' });
    await runObsConnectionTest();
    expect(status.textContent).toBe('DoD Studio is still using this OBS');
    expect(isObsConnected()).toBe(true);
  });

  it("only asks whether OBS is there before a batch, and leaves the user's own settings out", async () => {
    await runObsConnectionTest({ setUp: false });
    expect(obsTestConnection.mock.calls[0][0].setUp).toBe(false);
    expect(isObsConnected()).toBe(true);
    expect(status.textContent).toContain('33.0.0');
    expect(status.textContent).not.toMatch(/Mine|1920x1080|OBS canvas is/);
  });
});

it("keeps a batch's warning up until it is closed", () => {
  const handlers = {};
  const toast = vi.fn();
  startObsWarnings({ listenTo: (name, h) => { handlers[name] = h; }, toast });
  // capture_manager.rs's name for it.
  handlers.obs_warning({ payload: 'not back yet' });
  expect(toast).toHaveBeenCalledWith('not back yet', 'warning', 0, { sticky: true });
});
