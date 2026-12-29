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
    SKIP_TITLE: "Setup won't open by itself again. Open it from Help when you want it.",
    // Its first step (setup_question.js), and the same answers in Settings, under App.
    USE_TITLE: 'What do you want DoD Studio for?',
    USE_LABEL: 'What you use Studio for:',
    USE_LATER: 'You can change this later in Settings, under App.',
    USE_NOT_ANSWERED: 'Decides which steps you need',
    USES: {
      capture: {
        label: 'Capture and render clips for me',
        hint: 'Studio records the kills you pick and turns them into videos.',
        needs: 'Every step on the left',
      },
      commands: {
        label: 'Just the in-game commands, I record myself',
        hint: "Studio's own console commands and window in the game.",
        needs: 'Half-Life and HLAE only',
      },
      demos: {
        label: 'Watch and look through demos',
        hint: 'Scoreboards and highlights, and watching them in the game.',
        needs: 'Half-Life, HLAE and your demos',
      },
    },
    CLIPS_FOR: 'The finished clips are for',
    CLIPS: {
      editing: { label: 'Editing', hint: 'ProRes 422 at 120 fps. Big files, made for editors.' },
      sharing: { label: 'Watching and sharing', hint: 'H.264 at 60 fps. Much smaller, and plays anywhere.' },
    },
    // The question's line in the list of steps, by its answer.
    ANSWERS: {
      editing: 'Capture and render, for editing',
      sharing: 'Capture and render, for watching and sharing',
      commands: 'Just the in-game commands',
      demos: 'Watch and look through demos',
    },
    usedForLog: (answer) => `Setup: Studio is used for "${answer}".`,
    clipSettingsLog: (codec, fps) => `Setup: render codec set to ${codec}, capture frame rate to ${fps}.`,
    // The one line on Demos while a step the answer needs is missing (setup_line.js).
    MISSING: { hl: 'Half-Life', hlae: 'HLAE', captures: 'a capture folder' },
    unfinished: (names) => {
      const list = names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names.at(-1)}` : names[0];
      return `Setup isn't finished: ${list} ${names.length > 1 ? 'are' : 'is'} missing.`;
    },
  },
};
