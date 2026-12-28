// strings/new_ui.js: the app's text for the new look's frame (page_shell.js) and its switch.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted } from '../plural.js';

export const NEW_UI_STRINGS = {
  NEW_UI: {
    // Configuration > Paths, in debug builds and builds made on this PC only.
    SWITCH_LABEL: 'New look (unfinished):',
    SWITCH_TITLE: "The redesigned window: a sidebar in place of the tabs, and new colours. Pages that aren't redrawn yet open as they are today. Only builds made for testing have this switch.",
    onLog: 'New look turned on.',
    offLog: 'New look turned off.',
    SIDEBAR_LABEL: 'Pages',
    GROUPS: {
      STUDIO: 'Studio',
      STUDIO_TOOLS: 'Studio tools',
      TOOLS: 'Tools',
    },
    PAGES: {
      DEMOS: 'Demos',
      CLIPS: 'Clips',
      BLENDER: 'Blender',
      PLAYERS: 'Players and sprays',
      MAP_LIGHTING: 'Map lighting',
      HD_TEXTURES: 'HD textures',
      ANALYZER: 'Analyzer',
      AUDITOR: 'Auditor',
      OVERVIEWS: 'Overviews',
      SETTINGS: 'Settings',
      HELP: 'Help',
      SETUP: 'Set up DoD Studio',
    },
    // Beside a page's title while it opens a page of today's under another name.
    CLIPS_NOTE: "Today's Render tab, until the Clips page is built",
    SETUP_NOTE: 'Studio finds what it can and only asks for the rest.',
    MAP_LIGHTING_NOT_BUILT: 'This page isn\'t built yet. Map light files already work: turn on "Apply map light files" in the game\'s Settings tab.',
    OPEN_GAME: 'Open the game',
    PROJECT_BADGE: 'ds',
    UNTITLED_PROJECT: 'Untitled project',
    UNSAVED: 'unsaved',
    projectCounts: (clips, demos) => `${counted(clips, 'clip', 'clips')} · ${counted(demos, 'demo', 'demos')}`,
  },
};
