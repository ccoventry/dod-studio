import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

vi.mock('./auditor_pane.js', () => ({ initAuditorPane: vi.fn() }));
vi.mock('./auditor_tabs.js', () => ({ initAuditorTabs: vi.fn() }));
vi.mock('./split_pane.js', () => ({ initSplitPane: vi.fn() }));
vi.mock('./backup_pane.js', () => ({ createBackupPane: vi.fn() }));
vi.mock('./repair_pane.js', () => ({ createRepairPane: vi.fn() }));
vi.mock('./p47_convert_pane.js', () => ({ createP47ConvertPane: vi.fn() }));
vi.mock('./demo_rename_ui.js', () => ({ initDemoRenamePane: vi.fn() }));
vi.mock('./auditor_in_build.js', () => ({ hasDemoAuditor: vi.fn() }));
vi.mock('./page_off.js', () => ({ drawPageOff: vi.fn() }));

import { initAuditorPane } from './auditor_pane.js';
import { initAuditorTabs } from './auditor_tabs.js';
import { initSplitPane } from './split_pane.js';
import { createBackupPane } from './backup_pane.js';
import { createRepairPane } from './repair_pane.js';
import { createP47ConvertPane } from './p47_convert_pane.js';
import { initDemoRenamePane } from './demo_rename_ui.js';
import { hasDemoAuditor } from './auditor_in_build.js';
import { drawPageOff } from './page_off.js';
import { startAuditorPage } from './auditor_page.js';

const TOOLS = [initAuditorPane, initAuditorTabs, initSplitPane, createBackupPane, createRepairPane, createP47ConvertPane, initDemoRenamePane];
const app = { getDemos: () => [], getProjectTeams: () => null, persist: vi.fn() };
let tab;

beforeEach(() => {
  tab = { removeAttribute: vi.fn() };
  vi.stubGlobal('document', { querySelector: (s) => (s === '.nav-tab-btn[data-nav="demo-auditor"]' ? tab : null) });
});
afterEach(() => { vi.unstubAllGlobals(); vi.clearAllMocks(); });

describe('startAuditorPage', () => {
  it('starts every tool and opens the tab in a build made on this PC', async () => {
    hasDemoAuditor.mockResolvedValue(true);
    await startAuditorPage(app);
    TOOLS.forEach((start) => expect(start).toHaveBeenCalledTimes(1));
    expect(tab.removeAttribute).toHaveBeenCalledWith('aria-disabled');
    expect(drawPageOff).not.toHaveBeenCalled();
  });

  it('starts none in an installed build, and says so on the tab', async () => {
    hasDemoAuditor.mockResolvedValue(false);
    await startAuditorPage(app);
    TOOLS.forEach((start) => expect(start).not.toHaveBeenCalled());
    expect(tab.removeAttribute).not.toHaveBeenCalled();
    expect(drawPageOff).toHaveBeenCalledWith(tab, "Temporarily disabled while it's being tested");
  });
});
