// The free space shown for the capture and export folders is that of the
// folders in effect: the open project's own on this PC, else Configuration's
// (#1085).

import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({
  calculateExportPoolSpace: vi.fn(),
  diagnoseCaptureOutputPaths: vi.fn(),
  logFrontendEvent: vi.fn(),
  setProjectFolders: vi.fn(async () => {}),
  renameProject: vi.fn(async () => {}),
}));
vi.mock('./pick_path.js', () => ({ pickPath: vi.fn() }));
vi.mock('./capture_output_status.js', () => ({ createCaptureOutputStatus: () => ({ decorateRow() {}, refresh() {} }) }));
vi.mock('./list_editor.js', () => ({ createListEditor: () => ({ render() {}, addItem() {}, removeItem() {} }) }));
vi.mock('./capture_pane.js', () => ({ refreshLaunchGuard: vi.fn() }));
vi.mock('./render_pane.js', () => ({ refreshExportFolders: vi.fn() }));
vi.mock('./capture_summary_ui.js', () => ({ renderCaptureSummary: vi.fn() }));
vi.mock('./config_wiring.js', () => ({ refreshSameDriveWarning: vi.fn() }));

const GIB = 1024 ** 3;
const indicator = { textContent: '' };
globalThis.document = { querySelector: (selector) => (selector === '#export-pool-free-indicator' ? indicator : null) };

const { createFolderPools } = await import('./folder_pools.js');
const { createProjectSettings, loadPcId } = await import('./project_settings.js');
const { calculateExportPoolSpace } = await import('./ipc_bridge.js');
const { refreshExportFolders } = await import('./render_pane.js');

loadPcId('pc');
const pools = createFolderPools({ getDemos: () => [], persist() {}, refreshSetup() {} });
const session = createProjectSettings({ markDirty: () => {} });
const own = { folders: { pc: { destinations: ['E:/own'], exports: ['F:/own'] } } };
const settled = () => new Promise((resolve) => { setTimeout(resolve); });

describe('the free space of the folders in effect', () => {
  beforeEach(async () => {
    vi.mocked(calculateExportPoolSpace).mockImplementation(async (drives) => (drives[0] === 'E:/own' ? 7 : 40) * GIB);
    session.clear();
    pools.load({ target_drives: ['D:/caps'], render_export_dirs: ['D:/clips'] });
    await settled();
  });

  it("follows a project as it opens and closes, the Render tab's too", async () => {
    expect(indicator.textContent).toContain('40.0');
    vi.mocked(refreshExportFolders).mockClear();
    await session.open(own, 'D:/p/movie.dodstudio');
    await settled();
    expect(indicator.textContent).toContain('7.0');
    expect(refreshExportFolders).toHaveBeenCalledTimes(1);
    session.clear();
    await settled();
    expect(indicator.textContent).toContain('40.0');
    expect(refreshExportFolders).toHaveBeenCalledTimes(2);
  });

  it('drops a slow answer about the folders of before', async () => {
    let answerSlowly;
    vi.mocked(calculateExportPoolSpace).mockImplementationOnce(() => new Promise((resolve) => { answerSlowly = resolve; }));
    pools.updateExportPoolIndicator();
    await session.open(own, 'D:/p/movie.dodstudio');
    await settled();
    answerSlowly(40 * GIB);
    await settled();
    expect(indicator.textContent).toContain('7.0');
  });
});
