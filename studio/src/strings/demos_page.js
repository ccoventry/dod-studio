// strings/demos_page.js: the app's text for the new look's Demos list (demos_page.js
// and the files it draws with). What it shares with today's queue stays in workspace.js.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted } from '../plural.js';

export const DEMOS_PAGE_STRINGS = {
  DEMOS_PAGE: {
    // The header
    ADD_BUTTON: '+ Add demos',
    ADD_TITLE: 'Add demo files, a folder, or every demo a player is in. Demos and folders dropped on the list are added too.',
    ADD_PANEL_LABEL: 'Add demos',
    LIST_MENU_LABEL: 'More for the list',
    // "Clear", as the questions they ask say.
    CLEAR_NO_WORK: 'Clear demos with no work',
    CLEAR_NO_WORK_TITLE: 'Takes out the demos shown that have no status, note, clip name, review mark or edited kill range. The files stay where they are.',
    CLEAR_TICKED: 'Clear ticked demos',
    CLEAR_TICKED_TITLE: 'Takes the ticked demos shown out of the list. The files stay where they are.',
    CLEAR_TICKED_NONE: 'Tick a demo first.',
    CLEAR_ALL: 'Clear all demos',
    CLEAR_ALL_TITLE: 'Takes out every demo shown. The files stay where they are.',
    LIST_EMPTY: 'The list has no demos.',
    HIDE_SCAN_LINE: 'Hide this line',

    // Search, order and filters
    SEARCH_PLACEHOLDER: 'Search name, path or map',
    SORT_BY_MAP: 'Map',
    SORT_BY_PLAYER: 'Player',
    filtersButton: (on) => (on ? `Filters · ${on}` : 'Filters'),
    FILTERS_LABEL: 'Filters',
    FILTER_WITH_KILLS: 'With kills',
    FILTER_WITH_KILLS_TITLE: 'Only demos with a kill by the recording player',
    FILTER_MULTI_KILL: 'Multi-kill',
    FILTER_MULTI_KILL_TITLE: 'Only demos with a highlight of two or more kills',
    FILTER_HEADSHOT: 'Headshot',
    FILTER_HEADSHOT_TITLE: 'Only demos with a headshot. A demo scanned before headshots were read shows none until it is scanned again.',
    FILTER_MY_WORK: 'Has my work',
    FILTER_MY_WORK_TITLE: 'Only demos with your work on them: a highlight with a status, a review mark, a note, a clip name or a narrowed kill range. The open demo stays listed until you open another.',
    RECORDED_BY: 'Recorded by',
    recordedBy: (player) => `Recorded by ${player}`,
    CLEAR_FILTERS: 'Clear all',
    CLOSE_FILTERS: 'Done',
    FILTERS_ON_LABEL: 'Filters on',
    removeFilter: (label) => `Remove filter ${label}`,

    // The tick bar
    TICK_BAR_LABEL: 'Ticked demos',
    TICK_HINT: 'None ticked',
    ticked: (ticked, total, hidden) => `${ticked} of ${total} ticked${hidden ? `, ${hidden} hidden` : ''}`,
    // With none ticked, a review takes every demo shown.
    reviewButton: (ticked, shown) => {
      if (ticked) return `Review ${ticked} in game`;
      if (shown > 1) return `Review all ${shown} in game`;
      return shown ? 'Review 1 in game' : 'Review in game';
    },
    REVIEW_OPTIONS_LABEL: 'Review options',
    REVIEW_OPTIONS_TITLE: 'What a review in the game plays, and how',
    REVIEW_PLAYS: 'Plays',
    // Beside the ticks while a review leaves highlights out by their mark.
    reviewPlays: (marks) => `Review plays: ${marks}`,

    // A demo's card
    highlights: (count) => counted(count, 'highlight', 'highlights'),
    toReview: (count) => `${count} to review`,
    REVIEWED: 'all reviewed',
    inProject: (count) => `${count} in project`,
    HAS_WORK: 'Has your work',
    forCapture: (count) => `${count} for capture`,
    FOR_CAPTURE_TITLE: 'Highlights ticked for the next capture batch',
    workTitle: (reasons) => `This demo has ${reasons.join(', ')}. "Clear demos with no work" keeps it.`,
    PARTS_TICK_TITLE: 'Tick every part of this half',
    LENGTH_TITLE: 'How long the demo is',
    moreFor: (name) => `More for ${name}`,
    CRASHED_MAP: 'Map crashed before',
    crashedMapTitle: (map, cause, seen) => `The game crashed on ${map} before. ${cause} ${seen}`,

    // Under the list
    shownDemos: (shown, total) => (shown === total ? counted(total, 'demo', 'demos') : `${shown} of ${counted(total, 'demo', 'demos')}`),
    totals: (demos, highlights, clips) => `${demos} · ${counted(highlights, 'highlight', 'highlights')} · ${clips} in project`,
    totalsTitle: (status, review, selected) => `The demos shown, added up\nStatus: ${status}\nReview: ${review}\nTicked for capture: ${selected}`,
    DROP_HERE: 'Drop demos or folders to add them',
    READING: 'Reading demos…',
    EMPTY: 'No demos yet. Add some with + Add demos, or drop demos or folders here.',
  },
};
