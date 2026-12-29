// strings/demos_page.js: the app's text for the new look's Demos list (demos_page.js
// and the files it draws with). What it shares with today's queue stays in workspace.js.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { DEMOS_LIST, LIST, withListWords } from '../list_words.js';
import { withCommas } from '../number_text.js';
import { plural } from '../plural.js';
import { CAPTURE_STRINGS } from './capture.js';
import { CAPTURE_CONFIG_STRINGS } from './capture_config.js';
import { COVERED_DEMOS_STRINGS } from './covered_demos.js';
import { HIGHLIGHTS_STRINGS } from './highlights.js';
import { MISSING_DEMOS_STRINGS } from './missing_demos.js';
import { QUEUE_ATTENTION_STRINGS } from './queue_attention.js';
import { RENDER_STRINGS } from './render.js';
import { REPAIR_STRINGS } from './repair.js';
import { SHELL_STRINGS } from './shell.js';
import { WORKSPACE_STRINGS } from './workspace.js';

/** "1 demo", "43,053 demos". */
const counted = (n, one, many) => `${withCommas(n)} ${plural(n, one, many)}`;

/** Today's texts `keys` of an area, their big numbers with commas. Only for texts that
 *  hold no name or path, whose digits are not a count. */
const withBigNumbers = (area, keys) => Object.fromEntries(keys.map((key) => {
  const say = area[key];
  return [key, (...args) => say(...args).replace(/\d{4,}/g, withCommas)];
}));
// Where today's texts name the demo queue, which this page calls the list. Only texts
// said the moment they are shown (a menu, a question, a toast, a row): one that stays
// drawn, like the HLTV box's choices, would keep the other look's word after a switch.
const { NOTHING_TO_REVIEW, fromGameAddingToast, fromGameNotAdded, hltvNoneChosen } = HIGHLIGHTS_STRINGS.REVIEW;
const { undoGone } = HIGHLIGHTS_STRINGS.SAME_HIGHLIGHT;
const LIST_AREAS = {
  CONTEXT_MENU: { texts: SHELL_STRINGS.CONTEXT_MENU, name: LIST },
  WORKSPACE: { texts: WORKSPACE_STRINGS.WORKSPACE, name: LIST },
  MAIN: { texts: WORKSPACE_STRINGS.MAIN, name: LIST },
  DEMO_GROUPS: { texts: WORKSPACE_STRINGS.DEMO_GROUPS, name: LIST },
  REVIEW: { texts: { NOTHING_TO_REVIEW, fromGameAddingToast, fromGameNotAdded, hltvNoneChosen }, name: LIST },
  SAME_HIGHLIGHT: { texts: { undoGone }, name: LIST },
  COVERED_DEMOS: { texts: COVERED_DEMOS_STRINGS.COVERED_DEMOS, name: LIST },
  REPAIR: { texts: REPAIR_STRINGS.REPAIR, name: LIST },
  QUEUE_ATTENTION: { texts: QUEUE_ATTENTION_STRINGS.QUEUE_ATTENTION, name: DEMOS_LIST },
};

const { MISSING_DEMOS } = MISSING_DEMOS_STRINGS;
// Kept from before the swap: asked for later, `MISSING_DEMOS.result` is the look's own
// below, which would call itself. The bar's text is the same.
const missingResult = MISSING_DEMOS.result;
const attentionText = QUEUE_ATTENTION_STRINGS.QUEUE_ATTENTION.barText;
const missingCounts = withBigNumbers(MISSING_DEMOS, [
  'line', 'checking', 'searching', 'samePlace', 'searchingNear', 'checkingFound', 'onlineOnlyNote', 'damagedFoundNote',
  'result', 'foundNote', 'othersOnlineOnly', 'othersStillOnlineOnly', 'othersSkipped', 'movedMessage', 'useLabel',
]);

// A player's group is named by every name they used.
const HEADING_CHARS = 80;
const headingName = (label) => {
  // By whole characters: an emoji is two of a text's own.
  const chars = [...label];
  return chars.length > HEADING_CHARS ? `${chars.slice(0, HEADING_CHARS).join('').trimEnd()}…` : label;
};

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
    TICK_BAR_LABEL: 'The demos shown',
    TICK_ALL_TITLE: 'Tick or untick every demo shown',
    ticked: (ticked, total, hidden) => `${withCommas(ticked)} of ${withCommas(total)} ticked${hidden ? `, ${withCommas(hidden)} hidden` : ''}`,
    reviewButton: (highlights) => `Review ${counted(highlights, 'highlight', 'highlights')} in the game`,
    REVIEW_OPTIONS_LABEL: 'Review options',
    REVIEW_OPTIONS_TITLE: 'What a review in the game plays, and how',
    REVIEW_PLAYS: 'Plays',
    // Under it while a review leaves highlights out by their mark.
    reviewPlays: (marks) => `Review plays: ${marks}`,

    // A demo's card
    HLTV_DEMO: 'HLTV demo',
    highlights: (count) => counted(count, 'highlight', 'highlights'),
    // The number of highlights, pointed at.
    statusTitle: (counts) => `On the Clips page: ${counts}.`,
    ticksForCapture: (count) => `${withCommas(count)} ticked for capture.`,
    workTitle: (reasons) => `This demo has ${reasons.join(', ')}. "Clear demos with no work" keeps it.`,
    PARTS_TICK_TITLE: 'Tick every part of this half',
    LENGTH_TITLE: 'How long the demo is',
    moreFor: (name) => `More for ${name}`,
    CRASHED_MAP: 'Map crashed before',
    crashedMapTitle: (map, cause, seen) => `The game crashed on ${map} before. ${cause} ${seen}`,

    // Over the cards: the demos shown, or the ticked ones, and their Review marks added up.
    KEY_LABEL: 'Review, all the demos shown',
    shownDemos: (shown, total) => (shown === total ? counted(total, 'demo', 'demos') : `${withCommas(shown)} of ${counted(total, 'demo', 'demos')}`),
    // The line for demos that need something, in place of Review & fix.
    FIX: 'Fix…',
    DROP_HERE: 'Drop demos or folders to add them',
    READING: 'Reading demos…',
    // Today's texts that say "select" for a tick, a big number bare, or "queue", by where they are
    // in the catalog: said this way while the look is on (instead_words.js).
    INSTEAD: withListWords({
      WORKSPACE: {
        rowCheckLabel: (demoName) => `Tick ${demoName}`,
        headingCheckLabel: (heading) => `Tick every demo in ${heading}`,
        groupHeader: (label, demos, highlights) =>
          `${headingName(label)} · ${counted(demos, 'demo', 'demos')}, ${counted(highlights, 'highlight', 'highlights')}`,
      },
      MAIN: {
        ...withBigNumbers(WORKSPACE_STRINGS.MAIN, [
          'scanDoneLine', 'scanCancelledLine', 'skippedStatusSuffix', 'testDemosStatusSuffix', 'projectOpenedLine', 'loadedDemosToast', 'lookingForMissingDemos',
          'scanCompleteToast', 'scanCancelledToast', 'removedSelectedToast', 'removeAllConfirm', 'clearedAllToast',
          'clearSummaryTracked', 'clearSummaryUntracked', 'filterScopeNote', 'removedUntrackedToast', 'keptWithTrackedWork',
          'exportPoolFree',
        ]),
        CLEAR_SELECTED_TITLE: 'Clear Ticked Demos',
        CLEAR_SELECTED_ANYWAY: 'Clear Ticked Anyway',
        NO_DEMOS_SELECTED: 'No demos ticked. Tick one in the list first.',
        allSelectedHiddenToast: (count) => `${plural(count, 'The ticked demo is', `All ${withCommas(count)} ticked demos are`)} hidden by the search or the filters, so there is nothing to take out.`,
        hiddenCheckedNote: (count) => ` (${counted(count, 'other ticked demo', 'other ticked demos')} hidden by the search or the filters ${plural(count, 'stays', 'stay')} in the list)`,
        removeSelectedConfirm: (count, hiddenNote) => `Remove ${counted(count, 'ticked demo', 'ticked demos')} from the list?${hiddenNote}`,
      },
      // The capture bar under the list, and what a card's badges say.
      CAPTURE: withBigNumbers(CAPTURE_STRINGS.CAPTURE, [
        'insufficientSpaceWarning', 'insufficientSpaceMakesRoom', 'insufficientSpaceRendersMakeRoom', 'insufficientDiskSpaceToast',
      ]),
      CAPTURE_CONFIG: withBigNumbers(CAPTURE_CONFIG_STRINGS.CAPTURE_CONFIG, ['footerRequiredSpace']),
      WINDOWS_DRIVE: withBigNumbers(RENDER_STRINGS.WINDOWS_DRIVE, ['noneUsableWarning', 'someUsableWarning', 'keptFreeNote']),
      ENTITY_LIMIT: {
        ...withBigNumbers(CAPTURE_CONFIG_STRINGS.ENTITY_LIMIT, ['badgeTitle']),
        ANNIVERSARY_HINT: CAPTURE_CONFIG_STRINGS.ENTITY_LIMIT.ANNIVERSARY_HINT.replace(/\d{4,}/g, withCommas),
      },
      REVIEW: withBigNumbers(HIGHLIGHTS_STRINGS.REVIEW, ['startedToast', 'noLikelyLeft']),
      MISSING_DEMOS: {
        ...missingCounts,
        // One row's own look says its demo's name and no count.
        result: (found) => (found.name ? missingResult(found) : missingCounts.result(found)),
      },
      QUEUE_ATTENTION: {
        ...withBigNumbers(QUEUE_ATTENTION_STRINGS.QUEUE_ATTENTION, ['removeAllConfirm']),
        // Damage alone in plain words; the rest as today, without its sign.
        barText: (demos, counts) => (counts.repair === demos && Object.values(counts).filter(Boolean).length === 1
          ? `${counted(demos, 'demo is', 'demos are')} damaged`
          : attentionText(demos, counts).replace(/^⚠ /, '').replace(/\d{4,}/g, withCommas)),
      },
      BATCH_CATCH_UP: {
        NOTHING_TO_MARK: CAPTURE_STRINGS.BATCH_CATCH_UP.NOTHING_TO_MARK.replace('the open queue', 'the open project'),
      },
    }, LIST_AREAS),

    EMPTY: 'No demos yet. Add some with + Add demos, or drop demos or folders here.',
  },
};
