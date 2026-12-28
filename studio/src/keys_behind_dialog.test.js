// The keys two panes listen for on the whole page do nothing under a page of the new
// look (nav.js's isPageCovered), nor while a dialog is open: its box has the focus and is no text field, so Enter for the
// unsaved-changes prompt loaded the Demo Analyzer's demo again behind it.

import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./ipc_bridge.js', async (original) => ({
  ...Object.fromEntries(Object.keys(await original()).map((name) => [name, vi.fn(async () => [])])),
  defaultBrowseDir: vi.fn(async () => null),
  browseDirectory: vi.fn(async () => ({ dirs: [], demos: [{ name: 'a.dem', path: 'D:\\d\\a.dem' }, { name: 'b.dem', path: 'D:\\d\\b.dem' }] })),
}));

const listeners = [];
const listen = (type, fn) => { if (type === 'keydown') listeners.push(fn); };
const dialog = { style: { display: 'none' } };
let analyzerShown = true;
const queueRows = [0, 1].map((i) => ({
  classList: { contains: () => i === 0 },
  querySelector: () => null,
  scrollIntoView: () => {},
  click: vi.fn(),
}));
vi.stubGlobal('CSS', { escape: (text) => text });
vi.stubGlobal('window', { addEventListener: listen });
vi.stubGlobal('document', {
  activeElement: { tagName: 'DIV' },
  addEventListener: listen,
  querySelector: (sel) => {
    if (sel === '#pane-demo-analyzer') return { style: { display: analyzerShown ? '' : 'none' } };
    if (sel === '.nav-tab-btn.active') return { dataset: { nav: analyzerShown ? 'analyzer' : 'workspace' } };
    return null;
  },
  querySelectorAll: (sel) => {
    if (sel === '.modal') return [dialog];
    return sel.startsWith('#master-demo-table-body') ? queueRows : [];
  },
});

const { startAnalyzerBrowser, revealDemo } = await import('./analyzer_browser.js');
const { initMasterPane } = await import('./master_pane.js');
const { setPageCovered } = await import('./nav.js');
const openDemo = vi.fn();
startAnalyzerBrowser({ openDemo });
initMasterPane();
await revealDemo('D:\\d\\a.dem');

/** Presses `key` with the dialog open or not; whether anything took it. */
function press(key, { dialogOpen, target }) {
  dialog.style.display = dialogOpen ? 'flex' : 'none';
  const preventDefault = vi.fn();
  for (const fn of listeners) fn({ key, preventDefault, target });
  return preventDefault.mock.calls.length > 0;
}

beforeEach(() => {
  openDemo.mockClear();
  queueRows[1].click.mockClear();
});

describe('keys for the page, with a dialog open', () => {
  it("Enter does not load the Demo Analyzer's demo again", () => {
    analyzerShown = true;
    press('Enter', { dialogOpen: true });
    expect(openDemo).not.toHaveBeenCalled();
    press('Enter', { dialogOpen: false });
    expect(openDemo).toHaveBeenCalledWith('D:\\d\\a.dem');
  });

  it("the arrows do not move the Demo Analyzer's cursor", () => {
    analyzerShown = true;
    expect(press('ArrowDown', { dialogOpen: true })).toBe(false);
    expect(press('ArrowDown', { dialogOpen: false })).toBe(true);
  });

  it('the arrows do not pick another demo in the queue', () => {
    analyzerShown = false;
    press('ArrowDown', { dialogOpen: true });
    expect(queueRows[1].click).not.toHaveBeenCalled();
    press('ArrowDown', { dialogOpen: false });
    expect(queueRows[1].click).toHaveBeenCalledTimes(1);
  });
});

it("the arrows are a field's own in Configuration and Render, the queue's anywhere else", () => {
  analyzerShown = false;
  const fieldIn = (panel) => ({ closest: (sel) => (sel.includes(panel) && sel.includes('select') ? {} : null) });
  for (const panel of ['#export-config-panel', '#render-studio-panel']) {
    expect(press('ArrowDown', { dialogOpen: false, target: fieldIn(panel) })).toBe(false);
  }
  expect(queueRows[1].click).not.toHaveBeenCalled();
  expect(press('ArrowDown', { dialogOpen: false, target: fieldIn('#queue-group-by') })).toBe(true);
});

it('keys stay off a page that another stands over', () => {
  analyzerShown = true;
  setPageCovered(true);
  expect(press('ArrowDown', { dialogOpen: false })).toBe(false);
  press('Enter', { dialogOpen: false });
  expect(openDemo).not.toHaveBeenCalled();
  analyzerShown = false;
  press('ArrowDown', { dialogOpen: false });
  expect(queueRows[1].click).not.toHaveBeenCalled();
  setPageCovered(false);
  press('ArrowDown', { dialogOpen: false });
  expect(queueRows[1].click).toHaveBeenCalledTimes(1);
});
