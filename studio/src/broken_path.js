// broken_path.js
// What Start Capture Batch offers when hl.exe or HLAE isn't where its setting says: a
// button on the message that opens that setting.

import { diagnoseExecutablePaths } from './ipc_bridge.js';
import { switchNavTab } from './nav.js';
import { openSetting } from './capture_summary_ui.js';
import { STRINGS } from './strings.js';

/** The toast button, `{ label, onClick }`: HLAE's setting when that path is the wrong
 *  one, which is checked first (validate_paths), else Half-Life's. */
export async function openBrokenPath(hlaePath) {
  const [hlae] = await diagnoseExecutablePaths([hlaePath]).catch(() => []);
  const field = hlae === 'ok' ? '#hl-install-choice' : '#hlae-path-input';
  return {
    label: STRINGS.CAPTURE.OPEN_BROKEN_PATH,
    onClick: () => {
      switchNavTab('workspace');
      openSetting('tab-path-routing', field);
    },
  };
}
