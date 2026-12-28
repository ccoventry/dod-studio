import { describe, it, expect } from 'vitest';
import { coversToday, shellPages, pageAt, configTabFor, isSettingsTab, ownPage, projectCard } from './page_shell_logic.js';

const TABS = ['workspace', 'demo-auditor', 'demo-analyzer', 'hd-textures', 'overviews', 'blender'].map((nav) => ({ nav, label: nav }));
const ids = (group) => group.pages.map((p) => p.id);

describe('shellPages', () => {
  it('lists every page in its group, with Help and Settings at the foot', () => {
    const { groups, foot } = shellPages(TABS);
    expect(groups.map((g) => g.label)).toEqual(['Studio', 'Studio tools', 'Tools']);
    expect(groups.map(ids)).toEqual([
      ['demos', 'clips', 'blender'],
      ['players', 'map-lighting', 'hd-textures'],
      ['analyzer', 'auditor', 'overviews'],
    ]);
    expect(foot.map((p) => p.id)).toEqual(['help', 'settings']);
  });

  it('puts a top tab it does not know at the end of Tools under its own name, and only there', () => {
    const { groups } = shellPages([...TABS, { nav: 'commands', label: 'Commands' }]);
    const tools = groups[2].pages;
    expect(tools.map((p) => p.id)).toEqual(['analyzer', 'auditor', 'overviews', 'commands']);
    expect(tools[3]).toMatchObject({ label: 'Commands', opens: { nav: 'commands' } });
    expect(ids(groups[0])).not.toContain('commands');
    // The list the next call starts from is untouched.
    expect(ids(shellPages(TABS).groups[2])).toEqual(['analyzer', 'auditor', 'overviews']);
  });

  it('a page that opens nothing says why', () => {
    const pages = shellPages(TABS).groups.flatMap((g) => g.pages);
    const closed = pages.filter((p) => !p.opens);
    expect(closed.map((p) => p.id)).toEqual(['map-lighting']);
    expect(closed[0].reason).toMatch(/isn't built yet/);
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
  const { groups, foot: [, settings] } = shellPages(TABS);
  const [demos, players] = [groups[0].pages[0], groups[1].pages[0]];
  expect(configTabFor(settings, 'tab-players', 'tab-timing')).toBe('tab-timing');
  expect(configTabFor(settings, 'tab-paths', 'tab-timing')).toBe(null);
  expect(configTabFor(players, 'tab-paths', 'tab-paths')).toBe('tab-players');
  expect(configTabFor(demos, 'tab-players', 'tab-timing')).toBe(null);
  expect([isSettingsTab('tab-players'), isSettingsTab('tab-paths')]).toEqual([false, true]);
});

it('covers today’s page with the frame’s own pages, and the queue with every other page of the Studio tab', () => {
  const { groups, foot: [help, settings] } = shellPages(TABS);
  const [[demos, clips, blender], [players]] = groups.map((g) => g.pages);
  expect([help, ownPage('setup'), settings, players, clips].map(coversToday)).toEqual([true, true, true, true, true]);
  expect([demos, blender, null].map(coversToday)).toEqual([false, false, false]);
});

describe('projectCard', () => {
  it('names a saved project after its file and gives the whole path to hover', () => {
    expect(projectCard({ path: 'D:\\Movies\\WSOD 25.dodstudio', unsaved: false, clips: 1, demos: 2 })).toEqual({
      name: 'WSOD 25', line: '1 clip · 2 demos', newer: false, title: 'D:\\Movies\\WSOD 25.dodstudio', unsaved: false,
    });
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
