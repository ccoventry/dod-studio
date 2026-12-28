// strings/highlights_side.js: the app's text for the new look's highlights, the right
// side of the Demos page (highlights_side.js). What it shares with Highlight Details
// and the row menu stays in highlights.js and shell.js.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { HIGHLIGHTS_STRINGS } from './highlights.js';

const SAME = { ...HIGHLIGHTS_STRINGS.SAME_HIGHLIGHT };
const tickAll = (text) => text.replace('Select All', 'Tick all');

export const HIGHLIGHTS_SIDE_STRINGS = {
  HIGHLIGHTS_SIDE: {
    LABEL: 'The open demo',
    REVIEW_TITLE: 'Plays this demo\'s highlights in the game, one after another. Which of them, and whose in an HLTV demo, is set under Review options, beside the list\'s own Review button. The Player box here doesn\'t change it.',
    ticked: (count, shown, hidden) => `${count ? `${count} of ${shown}` : 'None'} ticked${hidden ? `, ${hidden} hidden` : ''}`,
    TICKED_TITLE: 'Highlights the next capture batch takes. Hidden: ticked ones the Player box leaves out.',
    EMPTY: 'Open a demo in the list to see its highlights here.',
    MARKS_TITLE: `${HIGHLIGHTS_STRINGS.HIGHLIGHTS.REVIEW_TITLE} Press the chosen one again to clear it.`,
    // Today's texts that name what this look calls or places differently, by where they
    // are in the catalog: said this way while it is on. One word for a tick everywhere.
    INSTEAD: {
      HIGHLIGHTS: {
        SELECT_ALL_LABEL: 'Tick all',
        SELECT_ALL_CB_TITLE: 'Ticks or unticks every highlight shown',
        rowCheckLabel: (rowNum) => `Tick highlight ${rowNum}`,
        SKIPPED_CB_TITLE: 'Marked Skip, so it can\'t be captured. Press Skip again, or Keep or Maybe, to use it.',
      },
      SAME_HIGHLIGHT: {
        badgeTitle: (...args) => tickAll(SAME.badgeTitle(...args)),
        CHECKBOX_TITLE: tickAll(SAME.CHECKBOX_TITLE),
        OTHER_COPY_SKIP_CHECKBOX_TITLE: tickAll(SAME.OTHER_COPY_SKIP_CHECKBOX_TITLE),
        conflictTitle: (...args) => tickAll(SAME.conflictTitle(...args)),
      },
      ANALYZER: {
        EMPTY_PICK_DEMO: 'Pick a folder and demo on the left, browse for a file, or open a demo on the Demos page and press "Open in Demo Analyzer".',
        EMPTY_PICK_DEMO_JS_FALLBACK: 'Browse for a demo file, or open a demo on the Demos page and press "Open in Demo Analyzer".',
      },
      CAPTURE: {
        NO_HIGHLIGHTS_SELECTED_WARNING: 'No highlights ticked. Open a demo and tick at least one before starting a capture.',
      },
    },
  },
};
