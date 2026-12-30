// auditor_page.js
// The Demo Auditor's page: its tabs' tools, wired where this build has it. An
// installed build doesn't (auditor_in_build.js): its tab stays in the top bar,
// grey and with the reason, nothing opens the page, and no tool starts, so none
// looks at a drive or asks the backend anything. The page's elements stay in the
// window either way: settings_sync.js reads and saves their settings, so what was
// chosen is still there once the page is back.

import { initAuditorPane } from './auditor_pane.js';
import { initAuditorTabs } from './auditor_tabs.js';
import { initSplitPane } from './split_pane.js';
import { createBackupPane } from './backup_pane.js';
import { createRepairPane } from './repair_pane.js';
import { createP47ConvertPane } from './p47_convert_pane.js';
import { initDemoRenamePane } from './demo_rename_ui.js';
import { hasDemoAuditor } from './auditor_in_build.js';
import { drawPageOff } from './page_off.js';
import { STRINGS } from './strings.js';

/** `getDemos` is the project's queue, `getProjectTeams` its Teams list, and
 *  `persist` saves the app settings. */
export async function startAuditorPage({ getDemos, getProjectTeams, persist }) {
  const tab = document.querySelector('.nav-tab-btn[data-nav="demo-auditor"]');
  if (!await hasDemoAuditor()) {
    drawPageOff(tab, STRINGS.NAV.PAGE_OFF_REASON);
    return;
  }
  initAuditorPane({ getDemos, onSettingsChange: persist });
  const backupPane = createBackupPane({ onSettingsChange: persist }); // Backups (#1331)
  initAuditorTabs((tab) => { if (tab === 'backups') backupPane?.refresh(); });
  initSplitPane();
  createRepairPane(); // Damaged Demos (#15)
  createP47ConvertPane(); // its old protocol-47 demos (#1553)
  initDemoRenamePane({ projectTeams: getProjectTeams, onChange: persist });
  // Shut in index.html until here, so no click comes before its tools are wired.
  tab.removeAttribute('aria-disabled');
}
