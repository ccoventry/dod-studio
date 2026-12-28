// strings/demos_page.js: the app's text for the new look's Demos list (demos_page.js
// and the files it draws with). What it shares with today's queue stays in workspace.js.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { withCommas } from '../number_text.js';
import { plural } from '../plural.js';
import { HIGHLIGHTS_STRINGS } from './highlights.js';

/** "1 demo", "43,053 demos". */
const counted = (n, one, many) => `${withCommas(n)} ${plural(n, one, many)}`;

const { startedToast } = HIGHLIGHTS_STRINGS.REVIEW;
// A player's group is named by every name they used.
const HEADING_CHARS = 80;
const headingName = (label) => (label.length > HEADING_CHARS ? `${label.slice(0, HEADING_CHARS).trimEnd()}…` : label);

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
    TICK_ALL_TITLE: 'Tick or untick every demo shown',
    ticked: (ticked, total, hidden) => `${withCommas(ticked)} of ${withCommas(total)} ticked${hidden ? `, ${withCommas(hidden)} hidden` : ''}`,
    reviewButton: (highlights) => `Review ${counted(highlights, 'highlight', 'highlights')}`,
    REVIEW_OPTIONS_LABEL: 'Review options',
    REVIEW_OPTIONS_TITLE: 'What a review in the game plays, and how',
    REVIEW_PLAYS: 'Plays',
    // Beside the ticks while a review leaves highlights out by their mark.
    reviewPlays: (marks) => `Review plays: ${marks}`,

    // A demo's card
    HLTV_DEMO: 'HLTV demo',
    highlights: (count) => counted(count, 'highlight', 'highlights'),
    ticksForCapture: (count) => `${withCommas(count)} ticked`,
    TICKS_FOR_CAPTURE_TITLE: 'Highlights ticked for the next capture batch',
    workTitle: (reasons) => `This demo has ${reasons.join(', ')}. "Clear demos with no work" keeps it.`,
    PARTS_TICK_TITLE: 'Tick every part of this half',
    LENGTH_TITLE: 'How long the demo is',
    moreFor: (name) => `More for ${name}`,
    CRASHED_MAP: 'Map crashed before',
    crashedMapTitle: (map, cause, seen) => `The game crashed on ${map} before. ${cause} ${seen}`,

    // Over the cards: what their four Review numbers are, with the totals
    KEY_LABEL: 'Review, all the demos shown',
    KEY_TITLE: 'The demos shown, added up: highlights with no Review mark yet / Keep / Maybe / Skip (– / K / M / S). Each card has its own four numbers under these, in the same order.',

    // Under the list
    shownDemos: (shown, total) => (shown === total ? counted(total, 'demo', 'demos') : `${withCommas(shown)} of ${counted(total, 'demo', 'demos')}`),
    // "for capture", since the demos have ticks of their own.
    totals: (demos, highlights, ticked) => `${demos} · ${counted(highlights, 'highlight', 'highlights')} · ${withCommas(ticked)} ticked for capture`,
    totalsTitle: (status, review, ticked) => `The demos shown, added up\nStatus: ${status}\nReview: ${review}\nTicked for capture: ${withCommas(ticked)}`,
    DROP_HERE: 'Drop demos or folders to add them',
    READING: 'Reading demos…',
    // Today's texts that say "select" for a tick, or a big number bare, by where they are
    // in the catalog: said this way while the look is on (instead_words.js).
    INSTEAD: {
      WORKSPACE: {
        rowCheckLabel: (demoName) => `Tick ${demoName}`,
        headingCheckLabel: (heading) => `Tick every demo in ${heading}`,
        groupHeader: (label, demos, highlights) =>
          `${headingName(label)} · ${counted(demos, 'demo', 'demos')}, ${counted(highlights, 'highlight', 'highlights')}`,
      },
      MAIN: {
        CLEAR_SELECTED_TITLE: 'Clear Ticked Demos',
        CLEAR_SELECTED_ANYWAY: 'Clear Ticked Anyway',
        NO_DEMOS_SELECTED: 'No demos ticked. Tick one in the list first.',
        allSelectedHiddenToast: (count) => `${plural(count, 'The ticked demo is', `All ${withCommas(count)} ticked demos are`)} hidden by the search or the filters, so there is nothing to take out.`,
        hiddenCheckedNote: (count) => ` (${counted(count, 'other ticked demo', 'other ticked demos')} hidden by the search or the filters ${plural(count, 'stays', 'stay')} in the list)`,
        removeSelectedConfirm: (count, hiddenNote) => `Remove ${counted(count, 'ticked demo', 'ticked demos')} from the queue?${hiddenNote}`,
      },
      REVIEW: {
        startedToast: (count, ...rest) => startedToast(count, ...rest).replace(String(count), withCommas(count)),
      },
    },

    EMPTY: 'No demos yet. Add some with + Add demos, or drop demos or folders here.',
  },
};
