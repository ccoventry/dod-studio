// strings/highlights_side.js: the app's text for the new look's highlights, the right
// side of the Demos page (highlights_side.js). What it shares with Highlight Details
// and the row menu stays in highlights.js and shell.js.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { withCommas } from '../number_text.js';
import { plural } from '../plural.js';
import { CAPTURE_STRINGS } from './capture.js';
import { HIGHLIGHTS_STRINGS } from './highlights.js';

/** "1 highlight", "1,204 highlights". */
const counted = (n, one, many) => `${withCommas(n)} ${plural(n, one, many)}`;
const LAST_BATCH = 'Last Batch';
const takesOnClips = (text) => text.replace(LAST_BATCH, 'Takes on the Clips page');
const { batchFinishedWithFailures } = CAPTURE_STRINGS.CAPTURE;
const SAME = { ...HIGHLIGHTS_STRINGS.SAME_HIGHLIGHT };
const tickAll = (text) => text.replace('Select All', 'Tick all');

export const HIGHLIGHTS_SIDE_STRINGS = {
  HIGHLIGHTS_SIDE: {
    LABEL: 'The open demo',
    REVIEW_TITLE: 'Plays this demo\'s highlights in the game, one after another. Which of them, and whose in an HLTV demo, is set under Review options, beside the list\'s own Review button. The Player box here doesn\'t change it.',
    EMPTY: 'Open a demo in the list to see its highlights here.',

    // The open demo's ⋯
    TICK_ALL: 'Tick all for capture',
    TICK_ALL_TITLE: 'Ticks every highlight shown here for the next capture, on the Clips page. Leaves out the skipped ones and those another copy stands for. Changes no mark.',
    tickedAll: (n) => (n ? `Ticked ${counted(n, 'highlight', 'highlights')} for capture, on the Clips page.` : 'They were all ticked for capture already, on the Clips page.'),
    tickAllLog: (n) => `Demos page: Tick all for capture ticked ${counted(n, 'highlight', 'highlights')}.`,
    tickAllUndoneLog: (n) => `Demos page: Tick all for capture undone, ${counted(n, 'tick', 'ticks')}.`,

    // A highlight's line
    numbered: (rowNum) => `Highlight ${rowNum}`,
    marks: (rowNum) => `${HIGHLIGHTS_STRINGS.HIGHLIGHTS.REVIEW_LABEL}, highlight ${rowNum}`,
    MARKS_TITLE: `${HIGHLIGHTS_STRINGS.HIGHLIGHTS.REVIEW_TITLE} Press the chosen one again to clear it.`,
    WATCH: '▶ Watch',
    watch: (rowNum) => `Watch highlight ${rowNum} in the game`,
    more: (rowNum) => `Highlight ${rowNum}: its kills, note and clip`,
    MORE_TITLE: 'Its kills one by one, which of them to clip, and your note',
    LESS_TITLE: 'Close',
    IN_CLIPS: 'In Clips',
    OPEN_IN_CLIPS_TITLE: 'Opens its clip on the Clips page, with its status, name and takes',

    // Its right-click menu, beside what the row menu and an open line call the same
    NOT_IN_CLIPS: 'Not on the Clips page yet. Mark it Keep or Maybe, or tick it for capture.',
    IN_ANALYZER_TITLE: 'Opens the whole demo there: its scoreboard, kills, chat and rounds',
    FOLDER_TITLE: 'Shows the demo that this highlight is in',
    UNTICK_FOR_CAPTURE: 'Untick for capture',
    ADD_NOTE: 'Add a note',
    EDIT_NOTE: 'Edit the note',
    EDIT_RANGE: 'Edit kill range',
    EDIT_RANGE_TITLE: 'Which of its kills to clip',
    ONE_KILL: 'It is one kill, so there is no other to leave out.',
    KILLS_UNKNOWN: 'This highlight is from an older scan, which kept no list of its kills. Rescan the demo first.',
    copyTime: (time) => `Copy Time (${time})`,
    COPY_TIME_TITLE: 'When it starts, on the clock of the game\'s demo player',
    WHAT_TIME: 'Time',

    // Under an open line
    KILLS: 'Kills',
    KILL_OUT_TITLE: 'Outside the kills to clip',
    CLIP_THESE: 'Clip these kills',
    RANGE_TO: 'to',
    NOTE: 'Note',
    ITS_CLIP: 'Its name, status and takes are with its clip.',
    THERE_BY_TICK: 'Ticked for the next capture, on the Clips page.',
    OPEN_IN_CLIPS: 'Open in Clips',
    TICK_FOR_CAPTURE: 'Tick for capture',
    TICK_FOR_CAPTURE_TITLE: 'Puts it on the Clips page for the next capture, with no mark. It leaves again once it is unticked.',
    UNTICK: 'Untick',
    tickLog: (on) => `Demos page: one highlight ${on ? 'ticked' : 'unticked'} for capture.`,

    // The line at the bottom
    clipsFromHere: (n, half) => (n
      ? `A Keep or a Maybe goes to Clips by itself. ${withCommas(n)} from this ${half ? 'half' : 'demo'} ${plural(n, 'is', 'are')} there.`
      : 'Mark a highlight Keep or Maybe and it goes to Clips, where you capture it.'),
    CAPTURING: 'A capture batch is running. Clips shows how far it is.',
    batchEnded: ({ title, detail }) => `The batch ended. ${title}.${detail ? ` ${detail}` : ''}`,
    OPEN_CLIPS: 'Open Clips',
    OPEN_CLIPS_TITLE: 'Opens the Clips page: with this demo\'s clips when it has some, or with all of them for a batch',

    // After what a review's end says.
    answersInClips({ keeps, maybes }) {
      const said = [keeps && counted(keeps, 'Keep', 'Keeps'), maybes && counted(maybes, 'Maybe', 'Maybes')].filter(Boolean).join(' and ');
      return ` ${said} ${plural(keeps + maybes, 'is', 'are')} in Clips.`;
    },
    COVERS_TICKED: 'Ticked in Clips',
    // Today's texts that name what this look calls or places differently, by where they
    // are in the catalog: said this way while it is on. One word for a tick everywhere.
    INSTEAD: {
      HIGHLIGHTS: {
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
        batchFinishedWithFailures: (...args) => takesOnClips(batchFinishedWithFailures(...args)),
        NO_HIGHLIGHTS_SELECTED_WARNING: 'No clips ticked. Tick at least one on the Clips page before starting a capture.',
      },
      OBS_DROP_RATE: {
        LAGGING_TITLE: takesOnClips(CAPTURE_STRINGS.OBS_DROP_RATE.LAGGING_TITLE),
      },
    },
  },
};
