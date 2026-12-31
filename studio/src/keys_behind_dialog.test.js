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

/** A box to press a key in: what it `is` (selectors), and the panel it stands in. Its
 *  `closest` reads a list of plain selectors, each maybe behind one `:is(#panel, …)`. */
const boxOf = (is, panel = '') => ({
  closest: (sel) => (sel.split(/, *(?![^(]*\))/).some((one) => {
    const [, panels, own] = one.match(/^(?::is\(([^)]*)\) )?(.+)$/);
    return is.includes(own) && (!panels || panels.split(', ').includes(panel));
  }) ? {} : null),
});

describe('the arrows in a box', () => {
  const arrowIn = (...box) => {
    analyzerShown = false;
    return press('ArrowDown', { dialogOpen: false, target: boxOf(...box) });
  };

  it.each([
    ['an open menu', ['.context-menu']],
    ['a dropdown', ['select']],
    ['a note', ['textarea']],
    ['a number box', ['input', 'input[type="number"]']],
    ['any box of Configuration', ['input'], '#export-config-panel'],
    ['any box of Render', ['input'], '#render-studio-panel'],
  ])('are its own in %s', (_, is, panel) => {
    expect(arrowIn(is, panel)).toBe(false);
    expect(queueRows[1].click).not.toHaveBeenCalled();
  });

  it("are the queue's in its search box", () => {
    expect(arrowIn(['input'], '#pane-workspace')).toBe(true);
    expect(queueRows[1].click).toHaveBeenCalledTimes(1);
  });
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
