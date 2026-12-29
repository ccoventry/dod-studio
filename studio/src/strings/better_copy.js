// strings/better_copy.js: the app's text for a demo that the project has a better copy of
// (better_copy_notice.js and demo_card.js, #1584). What a switch came to is in covered_demos.js.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

/** "This copy", or the part's file name when several are listed. */
const it = (part) => part ?? 'This copy';

export const BETTER_COPY_STRINGS = {
  BETTER_COPY: {
    // By better_copy.js's WORSE.
    what: {
      damaged: ({ part, clock }) => (clock ? `${it(part)} is damaged after ${clock}.` : `${it(part)} is damaged from its start.`),
      cutOff: ({ part, clock }) => (clock ? `${it(part)} was cut off at ${clock}.` : `${it(part)} was cut off at its start.`),
      shorter: ({ part }) => `You have a longer copy of ${part ?? 'this demo'}.`,
      other: ({ part }) => `You have a better copy of ${part ?? 'this demo'}.`,
    },
    which: ({ name, length, folder, repaired }) => `${repaired ? 'The repaired one is' : 'The good one is'} ${name}${length ? `, ${length}` : ''}, in ${folder}`,
    SWITCH: 'Switch to it',
    SWITCH_TITLE: 'Puts the other copy in this one\'s place, with your marks, notes, kills to clip, ticks, clip names and takes. No file is deleted.',
    SWITCHING: 'Checking its file…',
    KEEP: 'Keep this one',
    KEEP_TITLE: 'Keeps both in the project and doesn\'t say this again for this demo',
    CARD: 'Better copy in the project',
    cardTitle: (name) => `${name} is a better copy of this demo. Open this one to switch to it.`,
  },
};
