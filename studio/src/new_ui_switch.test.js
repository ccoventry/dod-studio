import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ hookDllOverrideAllowed: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./page_shell.js', () => ({ createPageShell: vi.fn() }));
vi.mock('./settings_page.js', () => ({ createSettingsPage: vi.fn() }));
vi.mock('./help_page.js', () => ({ createHelpPage: vi.fn() }));
vi.mock('./setup_page.js', () => ({ createSetupPage: vi.fn() }));

import { hookDllOverrideAllowed, logFrontendEvent } from './ipc_bridge.js';
import { createHelpPage } from './help_page.js';
import { createPageShell } from './page_shell.js';
import { createSettingsPage } from './settings_page.js';
import { createSetupPage } from './setup_page.js';
import { applyNewUi, projectSummary, readNewUi, startNewUi } from './new_ui_switch.js';

let page;
let shell;
let order;
const PAGES = { shell: createPageShell, settings: createSettingsPage, help: createHelpPage, setup: createSetupPage };
const app = () => ({ session: {}, getDemos: () => [], getTakeIndex: () => ({}), persist: vi.fn() });

beforeEach(() => {
  const onChange = [];
  page = {
    '#config-new-ui': { checked: false, addEventListener: (_type, fn) => onChange.push(fn), flip() { this.checked = !this.checked; onChange.forEach((fn) => fn()); } },
    '#new-ui-row': { style: { display: 'none' } },
  };
  vi.stubGlobal('document', { querySelector: (s) => page[s] ?? null });
  order = [];
  for (const [name, create] of Object.entries(PAGES)) {
    create.mockReturnValue({ show: vi.fn(() => order.push(`${name} on`)), hide: vi.fn(() => order.push(`${name} off`)) });
  }
  shell = createPageShell();
  createPageShell.mockClear();
});
afterEach(() => { vi.unstubAllGlobals(); vi.clearAllMocks(); });

it('is off in a settings file that never heard of it, and reads back what was loaded', () => {
  applyNewUi(undefined);
  expect(readNewUi()).toBe(false);
  applyNewUi(true);
  expect(page['#config-new-ui'].checked).toBe(true);
  page = {};
  expect(readNewUi()).toBe(true);
});

describe('startNewUi', () => {
  it('in an installed release keeps the switch hidden and draws today’s look, even saved on', async () => {
    hookDllOverrideAllowed.mockResolvedValue(false);
    applyNewUi(true);
    await startNewUi(app());
    expect(page['#new-ui-row'].style.display).toBe('none');
    expect(createPageShell).not.toHaveBeenCalled();
    // The saved choice survives the release's next save.
    expect(readNewUi()).toBe(true);
  });

  it('shows the new look at start-up when it is saved on', async () => {
    hookDllOverrideAllowed.mockResolvedValue(true);
    applyNewUi(true);
    await startNewUi(app());
    expect(page['#new-ui-row'].style.display).toBe('');
    expect(shell.show).toHaveBeenCalledTimes(1);
  });

  it('switching it shows or hides the look, saves and logs', async () => {
    hookDllOverrideAllowed.mockResolvedValue(true);
    applyNewUi(false);
    const a = app();
    await startNewUi(a);
    expect(shell.show).not.toHaveBeenCalled();
    page['#config-new-ui'].flip();
    expect(shell.show).toHaveBeenCalledTimes(1);
    page['#config-new-ui'].flip();
    expect(shell.hide).toHaveBeenCalledTimes(1);
    expect(a.persist).toHaveBeenCalledTimes(2);
    expect(logFrontendEvent.mock.calls).toEqual([['New look turned on.'], ['New look turned off.']]);
  });
});

it('puts each page in the frame once it is there, and takes them out before it', async () => {
  hookDllOverrideAllowed.mockResolvedValue(true);
  applyNewUi(false);
  await startNewUi(app());
  page['#config-new-ui'].flip();
  expect(order).toEqual(['shell on', 'settings on', 'help on', 'setup on']);
  order.length = 0;
  page['#config-new-ui'].flip();
  expect(order).toEqual(['setup off', 'help off', 'settings off', 'shell off']);
  expect(createSetupPage).toHaveBeenCalledWith(shell);
});

it('projectSummary counts the project’s demos and takes the unsaved mark from the save prompt', () => {
  const session = { currentPath: () => 'D:/a.dodstudio', needsSavePrompt: () => true, newerProjectNote: () => 'newer' };
  expect(projectSummary({ session, demos: [{ streaks: [] }, { streaks: [] }], takeIndex: {} }))
    .toEqual({ path: 'D:/a.dodstudio', unsaved: true, newer: 'newer', demos: 2, clips: 0 });
});
