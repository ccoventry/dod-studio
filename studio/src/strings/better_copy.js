// strings/better_copy.js: the app's text for a demo that the project or this PC has a better copy of
// (better_copy_notice.js and demo_card.js, #1584). What a switch came to is in covered_demos.js.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

/** "This copy", or the part's file name when several are listed. */
const it = (part) => part ?? 'This copy';

function which(repaired, scanned) {
  if (!scanned) return 'Another copy is';
  return repaired ? 'The repaired one is' : 'The good one is';
}

export const BETTER_COPY_STRINGS = {
  BETTER_COPY: {
    // By better_copy.js's WORSE.
    what: {
      damaged: ({ part, clock }) => (clock ? `${it(part)} is damaged after ${clock}.` : `${it(part)} is damaged from its start.`),
      cutOff: ({ part, clock }) => (clock ? `${it(part)} was cut off at ${clock}.` : `${it(part)} was cut off at its start.`),
      shorter: ({ part }) => `You have a longer copy of ${part ?? 'this demo'}.`,
      repaired: ({ part }) => `${it(part)} is a repaired one, with gaps where the damage was.`,
      other: ({ part }) => `You have a better copy of ${part ?? 'this demo'}.`,
    },
    which: ({ name, length, folder, repaired, scanned = true }) => `${which(repaired, scanned)} ${name}${length ? `, ${length}` : ''}, in ${folder}`,
    // After it, for one outside the project.
    NOT_IN_PROJECT: 'It isn\'t in the project.',
    NOT_SCANNED: 'It isn\'t in the project and hasn\'t been scanned yet, so Switch scans it first.',
    DRIVE_GONE: 'Its drive isn\'t connected now.',
    SWITCH: 'Switch to it',
    SWITCH_DRIVE_GONE: 'Connect its drive first',
    SWITCH_TITLE: 'Puts the other copy in this one\'s place, with your marks, notes, kills to clip, ticks, clip names and takes. No file is deleted.',
    SWITCHING: 'Checking its file…',
    SCANNING: 'Scanning it…',
    KEEP: 'Keep this one',
    KEEP_TITLE: 'Keeps both in the project and doesn\'t say this again for this demo',
    CARD: 'Better copy in the project',
    KEEP_TITLE_OUTSIDE: 'Leaves the project as it is and doesn\'t say this again for this demo',
    CARD_OUTSIDE: 'Better copy on this PC',
    CARD_UNSCANNED: 'Another copy on this PC',
    CARD_DRIVE_GONE: 'Another copy, on a drive that isn\'t connected',
    cardTitle: (name, scanned = true) => `${name} ${scanned ? 'is' : 'may be'} a better copy of this demo. Open this one to switch to it.`,
  },
};
