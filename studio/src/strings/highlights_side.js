// strings/highlights_side.js: the app's text for the new look's highlights, the right
// side of the Demos page (highlights_side.js). What it shares with Highlight Details
// and the row menu stays in highlights.js and shell.js.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

export const HIGHLIGHTS_SIDE_STRINGS = {
  HIGHLIGHTS_SIDE: {
    LABEL: 'The open demo',
    REVIEW_TITLE: 'Plays this demo\'s highlights in the game, one after another. Which of them it plays is set under Review options, beside the list\'s own Review button.',
    selected: (count, shown, hidden) => `${count ? `${count} of ${shown}` : 'None'} selected${hidden ? `, ${hidden} hidden` : ''}`,
    SELECTED_TITLE: 'Highlights ticked for the next capture batch. Hidden: ticked ones the Player box leaves out.',
    EMPTY: 'Open a demo in the list to see its highlights here.',
  },
};
