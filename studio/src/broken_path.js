// broken_path.js
// What Start Capture Batch says when hl.exe or HLAE isn't where its setting says: the
// reason, with a button that opens that setting.

import { diagnoseExecutablePaths } from './ipc_bridge.js';
import { switchNavTab } from './nav.js';
import { openSetting } from './capture_summary_ui.js';
import { showToast } from './toast.js';
import { STRINGS } from './strings.js';

const SHOWN_FOR_MS = 12000;

/** The message on screen, or the last one that was: a new press replaces it. */
let shown = null;

/** Says `reason`. The button opens HLAE's setting when that path is the wrong one, which
 *  is checked first (validate_paths), else Half-Life's. */
export async function showBrokenPath(reason, hlaePath) {
  const [hlae] = await diagnoseExecutablePaths([hlaePath]).catch(() => []);
  const field = hlae === 'ok' ? '#hl-install-choice' : '#hlae-path-input';
  shown?.remove();
  shown = showToast(reason, 'error', SHOWN_FOR_MS, {
    action: {
      label: STRINGS.CAPTURE.OPEN_BROKEN_PATH,
      onClick: () => {
        switchNavTab('workspace');
        openSetting('tab-path-routing', field);
      },
    },
  });
}
