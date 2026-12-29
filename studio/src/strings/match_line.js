// strings/match_line.js: the app's text for the line that the other demos of the open demo's
// match are on this PC (match_line.js, #1584).
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted } from '../plural.js';

export const MATCH_LINE_STRINGS = {
  MATCH_LINE: {
    // `isHltv`: the open demo is, so these are POV demos.
    onThisPc: (n, isHltv) => (n === 1
      ? `${isHltv ? 'A POV demo' : 'The HLTV demo'} of this match is on this PC too.`
      : `${counted(n, isHltv ? 'POV demo' : 'HLTV demo', isHltv ? 'POV demos' : 'HLTV demos')} of this match are on this PC too.`),
    add: (n) => (n === 1 ? 'Add it' : 'Add them'),
    ADDING: 'Adding…',
  },
};
