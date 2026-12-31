import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { switchNavTab, isPageOff } from './nav.js';

// The guard that keeps a switched-off page shut (page_off.js), whoever asks for it.

let tabs;
let panes;

function fakeTab(nav, { active = false, off = false } = {}) {
  const tab = { dataset: { nav }, active, getAttribute: (name) => (name === 'aria-disabled' && off ? 'true' : null) };
  tab.classList = { toggle: (_name, on) => { tab.active = on; } };
  return tab;
}

beforeEach(() => {
  tabs = [fakeTab('demo-analyzer', { active: true }), fakeTab('demo-auditor', { off: true }), fakeTab('blender')];
  panes = {
    '#pane-demo-analyzer': { style: { display: 'flex' } },
    '#pane-demo-auditor': { style: { display: 'none' } },
    '#pane-blender': { style: { display: 'none' } },
  };
  vi.stubGlobal('document', {
    querySelector: (selector) => panes[selector]
      ?? tabs.find((tab) => selector === `.nav-tab-btn[data-nav="${tab.dataset.nav}"]`) ?? null,
    querySelectorAll: () => tabs,
  });
});
afterEach(() => { vi.unstubAllGlobals(); });

const open = () => Object.keys(panes).filter((id) => panes[id].style.display !== 'none');
const active = () => tabs.filter((tab) => tab.active).map((tab) => tab.dataset.nav);

describe('switchNavTab', () => {
  it('leaves the open page as it is when the one asked for is switched off', () => {
    switchNavTab('demo-auditor');
    expect(open()).toEqual(['#pane-demo-analyzer']);
    expect(active()).toEqual(['demo-analyzer']);
  });

  it('opens any other page', () => {
    switchNavTab('blender');
    expect(open()).toEqual(['#pane-blender']);
    expect(active()).toEqual(['blender']);
  });
});

describe('isPageOff', () => {
  it('goes by aria-disabled, and a missing tab is not off', () => {
    expect(tabs.map(isPageOff)).toEqual([false, true, false]);
    expect(isPageOff(null)).toBe(false);
  });
});
