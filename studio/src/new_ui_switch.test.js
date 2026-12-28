import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ hookDllOverrideAllowed: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./page_shell.js', () => ({ createPageShell: vi.fn() }));
vi.mock('./demos_page.js', () => ({ createDemosPage: vi.fn() }));
vi.mock('./clips_page.js', () => ({ createClipsPage: vi.fn() }));
vi.mock('./highlights_side.js', () => ({ createHighlightsSide: vi.fn() }));

import { hookDllOverrideAllowed, logFrontendEvent } from './ipc_bridge.js';
import { createClipsPage } from './clips_page.js';
import { createDemosPage } from './demos_page.js';
import { createHighlightsSide } from './highlights_side.js';
import { createPageShell } from './page_shell.js';
import { applyNewUi, projectSummary, readNewUi, startNewUi } from './new_ui_switch.js';

let page;
let shell;
let demosPage;
let clipsPage;
let highlightsSide;
const app = () => ({ session: {}, getDemos: () => [], getTakeIndex: () => ({}), reviewMode: {}, persist: vi.fn() });

beforeEach(() => {
  const onChange = [];
  page = {
    '#config-new-ui': { checked: false, addEventListener: (_type, fn) => onChange.push(fn), flip() { this.checked = !this.checked; onChange.forEach((fn) => fn()); } },
    '#new-ui-row': { style: { display: 'none' } },
  };
  vi.stubGlobal('document', { querySelector: (s) => page[s] ?? null });
  shell = { show: vi.fn(), hide: vi.fn() };
  createPageShell.mockReturnValue(shell);
  demosPage = { show: vi.fn(), hide: vi.fn() };
  createDemosPage.mockReturnValue(demosPage);
  clipsPage = { show: vi.fn(), hide: vi.fn(), openOn: vi.fn() };
  createClipsPage.mockReturnValue(clipsPage);
  highlightsSide = { show: vi.fn(), hide: vi.fn() };
  createHighlightsSide.mockReturnValue(highlightsSide);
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
    expect(demosPage.show).toHaveBeenCalledTimes(1);
    expect(clipsPage.show).toHaveBeenCalledTimes(1);
    // The highlights open their clips on the page that has them.
    expect(createHighlightsSide).toHaveBeenCalledWith(expect.objectContaining({ openClips: clipsPage.openOn }));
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
    expect(demosPage.show).toHaveBeenCalledTimes(1);
    expect(demosPage.hide).toHaveBeenCalledTimes(1);
    expect(clipsPage.show).toHaveBeenCalledTimes(1);
    expect(clipsPage.hide).toHaveBeenCalledTimes(1);
    expect(highlightsSide.show).toHaveBeenCalledTimes(1);
    expect(highlightsSide.hide).toHaveBeenCalledTimes(1);
    expect(a.persist).toHaveBeenCalledTimes(2);
    expect(logFrontendEvent.mock.calls).toEqual([['New look turned on.'], ['New look turned off.']]);
  });
});

it('projectSummary counts the project’s demos and takes the unsaved mark from the save prompt', () => {
  const session = { currentPath: () => 'D:/a.dodstudio', needsSavePrompt: () => true, newerProjectNote: () => 'newer' };
  expect(projectSummary({ session, demos: [{ streaks: [] }, { streaks: [] }], takeIndex: {} }))
    .toEqual({ path: 'D:/a.dodstudio', unsaved: true, newer: 'newer', demos: 2, clips: 0 });
});
