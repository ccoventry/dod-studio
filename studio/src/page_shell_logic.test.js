import { describe, it, expect } from 'vitest';
import { coversToday, shellPages, pageAt, configTabFor, isSettingsTab, ownPage, projectCard, countText, nameWithCount } from './page_shell_logic.js';

const TABS = ['workspace', 'demo-auditor', 'demo-analyzer', 'hd-textures', 'overviews', 'blender'].map((nav) => ({ nav, label: nav }));
const ids = (group) => group.pages.map((p) => p.id);
const pageCalled = ({ groups }, id) => groups.flatMap((g) => g.pages).find((p) => p.id === id);

describe('shellPages', () => {
  it('lists every page in its group, with Help and Settings at the foot', () => {
    const { groups, foot } = shellPages(TABS);
    expect(groups.map((g) => g.label)).toEqual(['Studio', 'Tools']);
    expect(groups.map(ids)).toEqual([
      ['demos', 'clips'],
      ['blender', 'players', 'hd-textures', 'analyzer', 'auditor', 'overviews'],
    ]);
    expect(foot.map((p) => p.id)).toEqual(['help', 'settings']);
  });

  it('puts a top tab it does not know at the end of Tools under its own name, and only there', () => {
    const { groups } = shellPages([...TABS, { nav: 'commands', label: 'Commands' }]);
    const tools = groups[1].pages;
    expect(tools.map((p) => p.id)).toEqual(['blender', 'players', 'hd-textures', 'analyzer', 'auditor', 'overviews', 'commands']);
    expect(tools.at(-1)).toMatchObject({ label: 'Commands', opens: { nav: 'commands' } });
    expect(ids(groups[0])).not.toContain('commands');
    // The list the next call starts from is untouched.
    expect(ids(shellPages(TABS).groups[1])).not.toContain('commands');
  });

  it('lists a page whose tab is switched off, as off, and leaves the others on', () => {
    const tabs = TABS.map((tab) => ({ ...tab, off: tab.nav === 'demo-auditor' }));
    const off = shellPages([...tabs, { nav: 'commands', label: 'Commands', off: true }]).groups.flatMap((g) => g.pages).filter((p) => p.off);
    expect(off.map((p) => p.id)).toEqual(['auditor', 'commands']);
    expect(shellPages(TABS).groups.flatMap((g) => g.pages).filter((p) => p.off)).toEqual([]);
  });

  it('lists only pages that open', () => {
    const { groups, foot } = shellPages(TABS);
    expect([...groups.flatMap((g) => g.pages), ...foot].filter((p) => !p.opens && !p.own)).toEqual([]);
  });
});

describe('pageAt', () => {
  const pages = shellPages(TABS);
  const at = (place) => pageAt(pages, place)?.id ?? null;

  it.each([
    ['demos', { nav: 'workspace', subtab: 'highlights', configTab: 'tab-paths' }],
    ['clips', { nav: 'workspace', subtab: 'render', configTab: 'tab-paths' }],
    ['settings', { nav: 'workspace', subtab: 'configuration', configTab: 'tab-paths' }],
    ['players', { nav: 'workspace', subtab: 'configuration', configTab: 'tab-players' }],
    // The Studio tab's own subtabs stay marked active behind another top tab.
    ['analyzer', { nav: 'demo-analyzer', subtab: 'configuration', configTab: 'tab-players' }],
    ['blender', { nav: 'blender', subtab: 'highlights', configTab: 'tab-paths' }],
  ])('%s', (id, place) => expect(at(place)).toBe(id));

  it('is null where no page is', () => expect(at({ nav: 'nowhere' })).toBe(null));
});

describe('the frame’s own pages', () => {
  it('are at no place of today’s, so none is the open page by itself', () => {
    const { foot: [help] } = shellPages(TABS);
    expect(help).toEqual(ownPage('help'));
    expect(help.opens).toBe(undefined);
  });

  it('Setup marks Help’s line, which it is opened from', () => {
    expect(ownPage('setup')).toMatchObject({ label: 'Set up DoD Studio', under: 'help' });
  });
});

it('Settings leaves the Players tab for the last tab of its own, and keeps any other', () => {
  const pages = shellPages(TABS);
  const [, settings] = pages.foot;
  const [demos, players] = ['demos', 'players'].map((id) => pageCalled(pages, id));
  expect(configTabFor(settings, 'tab-players', 'tab-timing')).toBe('tab-timing');
  expect(configTabFor(settings, 'tab-paths', 'tab-timing')).toBe(null);
  expect(configTabFor(players, 'tab-paths', 'tab-paths')).toBe('tab-players');
  expect(configTabFor(demos, 'tab-players', 'tab-timing')).toBe(null);
  expect([isSettingsTab('tab-players'), isSettingsTab('tab-paths')]).toEqual([false, true]);
});

it('covers today’s page with the frame’s own pages, and the queue with every other page of the Studio tab', () => {
  const pages = shellPages(TABS);
  const [help, settings] = pages.foot;
  const [demos, clips, blender, players] = ['demos', 'clips', 'blender', 'players'].map((id) => pageCalled(pages, id));
  expect([help, ownPage('setup'), settings, players, clips].map(coversToday)).toEqual([true, true, true, true, true]);
  expect([demos, blender, null].map(coversToday)).toEqual([false, false, false]);
});

it('a page\'s count has commas, and is not there for none (part of #2273)', () => {
  expect([0, undefined, 7, 43053].map(countText)).toEqual(['', '', '7', '43,053']);
});

it('a page is read out with its count (part of #2273)', () => {
  expect([0, undefined, 43053].map((n) => nameWithCount('Demos', n))).toEqual(['Demos', 'Demos', 'Demos, 43,053']);
});

describe('projectCard', () => {
  it('names a saved project after its file and gives the whole path to hover', () => {
    expect(projectCard({ path: 'D:\\Movies\\WSOD 25.dodstudio', unsaved: false, clips: 1, demos: 2 })).toEqual({
      name: 'WSOD 25', line: '1 clip · 2 demos', newer: false, title: 'D:\\Movies\\WSOD 25.dodstudio', unsaved: false,
    });
  });

  it('writes its counts with commas (part of #2273)', () => {
    expect(projectCard({ path: null, clips: 1200, demos: 43053 }).line).toBe('1,200 clips · 43,053 demos');
  });

  it('takes the ending off an old .json project, and no other', () => {
    expect(projectCard({ path: 'D:/a.json', clips: 0, demos: 0 }).name).toBe('a');
    expect(projectCard({ path: 'D:/a.v2.dodstudio', clips: 0, demos: 0 }).name).toBe('a.v2');
  });

  it('says a newer build saved it in place of the counts, with what that means to hover', () => {
    expect(projectCard({ path: 'D:/a.dodstudio', unsaved: true, newer: 'Save makes a copy.', clips: 1, demos: 2 })).toMatchObject({
      line: 'Made with a newer DoD Studio', newer: true, title: 'D:/a.dodstudio • unsaved\nSave makes a copy.',
    });
  });

  it('says a project with no file is untitled, and unsaved', () => {
    expect(projectCard({ path: null, unsaved: true, clips: 0, demos: 0 })).toMatchObject({
      name: 'Untitled project', line: '0 clips · 0 demos', title: 'Untitled project • unsaved',
    });
  });
});
