// page_shell_logic.js
// What the new look's sidebar lists and which of its pages is open, with no DOM
// (page_shell.js draws it). A page is one of today's places to go: a top tab, and
// on the Studio tab a subtab, and in Configuration one of its tabs.

import { STRINGS } from './strings.js';
import { fileNameOf } from './path_display.js';
import { withCommas } from './number_text.js';

const { GROUPS, PAGES, SETUP_NOTE } = STRINGS.NEW_UI;

/** Configuration's tab that is a page of its own in the new look. */
const PLAYERS_TAB = 'tab-players';

/** The page that takes any Configuration tab but Players. */
const SETTINGS_PAGE = {
  id: 'settings',
  label: PAGES.SETTINGS,
  opens: { nav: 'workspace', subtab: 'configuration' },
  icon: 'M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M16 4v4M8 10v4M16 16v4',
};

/**
 * The frame's own pages, which none of today's buttons open (page_shell.js's
 * openOwn). Setup has no line of its own: it is opened from Help, whose line is
 * marked meanwhile (`under`).
 */
const HELP_PAGE = {
  id: 'help',
  label: PAGES.HELP,
  own: true,
  icon: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .8-1 1.5M12 17h.01',
};
const SETUP_PAGE = { id: 'setup', label: PAGES.SETUP, note: SETUP_NOTE, own: true, under: HELP_PAGE.id };

/** The own page called `id`. */
export const ownPage = (id) => [HELP_PAGE, SETUP_PAGE].find((page) => page.id === id);

/**
 * The sidebar's groups in order: Studio holds the project's demos and clips, Tools
 * every other page but those at the foot. `opens` is where a page is today, and
 * `count` names the number beside it (a key of page_shell.js's getProject()).
 */
const PAGE_GROUPS = [
  {
    label: GROUPS.STUDIO,
    pages: [
      { id: 'demos', label: PAGES.DEMOS, count: 'demos', opens: { nav: 'workspace', subtab: 'highlights' }, icon: 'M4 4h16v16H4zM8 4v16M16 4v16M4 9h4M4 15h4M16 9h4M16 15h4' },
      { id: 'clips', label: PAGES.CLIPS, count: 'clips', opens: { nav: 'workspace', subtab: 'render' }, icon: 'M4 6h16M4 12h16M4 18h10M18 16l3 2-3 2z' },
    ],
  },
  {
    label: GROUPS.TOOLS,
    pages: [
      { id: 'blender', label: PAGES.BLENDER, opens: { nav: 'blender' }, icon: 'M12 3l8 4.5v9L12 21l-8-4.5v-9zM12 12l8-4.5M12 12v9M12 12L4 7.5' },
      { id: 'players', label: PAGES.PLAYERS, opens: { nav: 'workspace', subtab: 'configuration', configTab: PLAYERS_TAB }, icon: 'M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8M4 21c0-4 4-6 8-6s8 2 8 6' },
      { id: 'hd-textures', label: PAGES.HD_TEXTURES, opens: { nav: 'hd-textures' }, icon: 'M3 5h18v14H3zM7 9v6M7 12h3M10 9v6M14 9v6h2a3 3 0 0 0 0-6z' },
      { id: 'analyzer', label: PAGES.ANALYZER, opens: { nav: 'demo-analyzer' }, icon: 'M4 20V10M10 20V4M16 20v-7M22 20H2' },
      { id: 'auditor', label: PAGES.AUDITOR, opens: { nav: 'demo-auditor' }, icon: 'M8 8h12v12H8zM16 8V4H4v12h4' },
      { id: 'overviews', label: PAGES.OVERVIEWS, opens: { nav: 'overviews' }, icon: 'M3 6l6-2 6 2 6-2v14l-6 2-6-2-6 2zM9 4v14M15 6v14' },
    ],
  },
];

/** A top tab the groups don't name yet: a new tab still gets a line. */
const NEW_TAB_ICON = 'M4 6h16v12H4zM8 10l3 2-3 2M13 15h4';

/**
 * The sidebar for the window's top tabs, `[{ nav, label, off }]`: `{ groups, foot }`.
 * A page whose tab is switched off in this version is `off` too (page_off.js).
 * A tab no page opens goes at the end of Tools under its own name, so one added
 * to the bar can't go missing here.
 */
export function shellPages(tabs) {
  const known = new Set(PAGE_GROUPS.flatMap((g) => g.pages).map((p) => p.opens?.nav));
  const extra = tabs
    .filter((tab) => !known.has(tab.nav))
    .map((tab) => ({ id: tab.nav, label: tab.label, opens: { nav: tab.nav }, icon: NEW_TAB_ICON }));
  const off = new Set(tabs.filter((tab) => tab.off).map((tab) => tab.nav));
  const groups = PAGE_GROUPS.map((g) => ({
    ...g,
    pages: [...g.pages, ...(g.label === GROUPS.TOOLS ? extra : [])]
      .map((page) => (off.has(page.opens.nav) ? { ...page, off: true } : page)),
  }));
  return { groups, foot: [HELP_PAGE, SETTINGS_PAGE] };
}

/** Whether a page is open while the window is at `place`: every part of the
 *  place it opens matches. */
function isOpenAt(page, place) {
  return !!page.opens && Object.entries(page.opens).every(([key, value]) => place[key] === value);
}

/**
 * The page `place` (`{ nav, subtab, configTab }`, the active buttons of today's
 * bars) shows, or null for none. Settings also matches on Players' tab, so the
 * page that names more of the place wins.
 */
export function pageAt({ groups, foot }, place) {
  const open = [...groups.flatMap((g) => g.pages), ...foot].filter((page) => isOpenAt(page, place));
  return open.sort((a, b) => Object.keys(b.opens).length - Object.keys(a.opens).length)[0] ?? null;
}

/** The Configuration tab to open with `page`, or null to leave it as it is:
 *  Settings has to leave the Players tab for the last one of its own. */
export function configTabFor(page, configTab, lastSettingsTab) {
  if (page.opens.configTab) return page.opens.configTab;
  return page.id === SETTINGS_PAGE.id && configTab === PLAYERS_TAB ? lastSettingsTab : null;
}

/** Whether a page hides the one whose keys today's bars leave on: the frame's own do,
 *  and the Studio tab's pages other than Demos hide the queue. */
export const coversToday = (page) => !!page?.own || (page?.opens?.nav === 'workspace' && page.opens.subtab !== 'highlights');

/** Whether a Configuration tab is one of Settings' own. */
export const isSettingsTab = (configTab) => configTab !== PLAYERS_TAB;

/** The count beside a page's name: nothing for none. */
export const countText = (n) => (n > 0 ? withCommas(n) : '');

/** A page's name with that count, for a screen reader. */
export const nameWithCount = (label, n) => [label, countText(n)].filter(Boolean).join(', ');

/** The project card for new_ui_switch.js's `projectSummary`: the file's name
 *  without its ending, what the project holds (or that a newer build saved it),
 *  and the whole path to hover. */
export function projectCard({ path, unsaved, newer, clips, demos }) {
  const S = STRINGS.NEW_UI;
  const name = path ? fileNameOf(path).replace(/\.(dodstudio|json)$/i, '') : S.UNTITLED_PROJECT;
  return {
    name,
    line: newer ? STRINGS.PROJECT_FILE.MADE_WITH_NEWER : S.projectCounts(clips, demos),
    newer: !!newer,
    title: [`${path || name}${unsaved ? ` • ${S.UNSAVED}` : ''}`, newer].filter(Boolean).join('\n'),
    unsaved,
  };
}
