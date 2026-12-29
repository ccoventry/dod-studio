import { beforeEach, expect, it, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ diagnoseExecutablePaths: vi.fn() }));
vi.mock('./nav.js', () => ({ switchNavTab: vi.fn() }));
vi.mock('./capture_summary_ui.js', () => ({ openSetting: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn(() => ({ remove: vi.fn() })) }));

import { diagnoseExecutablePaths } from './ipc_bridge.js';
import { openSetting } from './capture_summary_ui.js';
import { showToast } from './toast.js';
import { showBrokenPath } from './broken_path.js';

beforeEach(() => vi.clearAllMocks());

it.each([
  ['not_found', '#hlae-path-input'],
  ['ok', '#hl-install-choice'],
])('with HLAE %s the button opens %s', async (hlae, field) => {
  diagnoseExecutablePaths.mockResolvedValue([hlae]);
  await showBrokenPath('not found', 'D:/HLAE/HLAE.exe');
  showToast.mock.calls[0][3].action.onClick();
  expect(openSetting).toHaveBeenCalledWith('tab-path-routing', field);
});

it('opens HLAE when the check itself fails, and a second press replaces the message', async () => {
  diagnoseExecutablePaths.mockRejectedValue(new Error('no answer'));
  await showBrokenPath('not found', 'D:/HLAE/HLAE.exe');
  await showBrokenPath('not found', 'D:/HLAE/HLAE.exe');
  expect(showToast.mock.results[0].value.remove).toHaveBeenCalledTimes(1);
  showToast.mock.calls[1][3].action.onClick();
  expect(openSetting).toHaveBeenCalledWith('tab-path-routing', '#hlae-path-input');
});
