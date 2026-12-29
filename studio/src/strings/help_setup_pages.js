// strings/help_setup_pages.js: the app's text for the new look's Help page (help_page.js)
// and what its Setup page (setup_page.js) adds to the Setup window's own text.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

export const HELP_SETUP_PAGES_STRINGS = {
  // Help's items that open the online wiki, and what opening one says (help_links.js).
  HELP_LINKS: {
    GUIDE_ITEM: 'Guide (Online)',
    GUIDE_TITLE: 'Read how DoD Studio works, in your browser',
    // Not "Console Commands": C is Check for Updates' letter in this menu.
    COMMANDS_ITEM: 'In-Game Console Commands (Online)',
    COMMANDS_TITLE: 'Every ds_ command and what it does, in your browser',
    openedLog: (url) => `Help: opened ${url} in the browser.`,
    openFailed: (url, err) => `The page could not be opened in your browser: ${err}. Its address is ${url}`,
  },
  HELP_PAGE: {
    SETUP: {
      label: 'Set up DoD Studio',
      hint: 'The game, HLAE, FFmpeg, your folders and your demos, one step at a time.',
      button: 'Open setup',
    },
    GUIDE: {
      label: 'Guide',
      hint: 'How to go from a demo to a finished clip, and what each page is for. Opens in your browser.',
      button: 'Read the guide',
    },
    COMMANDS: {
      label: 'Console commands',
      hint: 'Every ds_ command you can use in the game, and what it does. Opens in your browser.',
      button: 'See the commands',
    },
    WHATS_NEW: {
      label: "What's new",
      hint: 'What changed in this version and the ones before it.',
      button: "See what's new",
    },
    REPORT: {
      label: 'Report a problem or suggest something',
      hint: 'You see everything it would send before you send it.',
      button: 'Write a report',
    },
    ABOUT: {
      label: 'About DoD Studio',
      hint: 'The version you have',
      button: 'About',
    },
    MOVED: 'Updates and the activity log are in Settings, under App.',
    MOVED_LINK: 'Open App settings',
  },
  SETUP_PAGE: {
    STEPS: 'Steps',
  },
};
