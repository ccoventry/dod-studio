// strings/queue_attention.js: the app's text for the Master Demo Queue's
// "needs attention" bar and its Review & fix window (#2065), which list
// every queued demo that needs something (maps, a split, a repair, a group)
// with its action. Part of the STRINGS catalog that ../strings.js
// assembles (#604).

const plural = (n, one, many) => (n === 1 ? one : many);

export const QUEUE_ATTENTION_STRINGS = {
  QUEUE_ATTENTION: {
    // The bar above the queue: "⚠ 17 demos need attention: 3 maps needed · 2 to split".
    barText: (demos, counts) => {
      const parts = [
        counts.maps && `${counts.maps} ${plural(counts.maps, 'map', 'maps')} needed`,
        counts.split && `${counts.split} to split`,
        counts.repair && `${counts.repair} damaged`,
        counts.group && `${counts.group} to group`,
        counts.camera && `${counts.camera} with no camera`,
      ].filter(Boolean);
      return `⚠ ${demos} ${plural(demos, 'demo needs', 'demos need')} attention: ${parts.join(' · ')}`;
    },
    BAR_BUTTON: 'Review & fix',
    BAR_BUTTON_TITLE: 'Open the list of demos that need something, each with its fix. Fixing them first saves a capture that comes out wrong.',
    // The window.
    TITLE: 'Needs attention',
    INTRO: 'These demos need something before they capture or play right. Each row has its fix; × hides a row until the project is opened again.',
    CLOSE: 'Close',
    ALL_CLEAR: 'Nothing needs attention.',
    SECTION_SPLIT: 'Two maps in one demo',
    SECTION_REPAIR: 'Damaged demos',
    SECTION_GROUP: 'Possible match halves',
    SECTION_CAMERA: 'No camera data',
    // The table columns.
    COLUMN_DEMO: 'Demo',
    COLUMN_PROBLEM: 'Problem',
    COLUMN_ACTION: 'Action',
    COLUMN_DISMISS: '',
    // The action buttons read plainly: the heading says what is wrong.
    SPLIT_BUTTON: 'Split',
    REPAIR_BUTTON: 'Repair',
    SPLIT_ALL: 'Split all',
    SPLIT_ALL_TITLE: 'Split every demo listed here, one after the other.',
    REPAIR_ALL: 'Repair all',
    REPAIR_ALL_TITLE: 'Repair every demo listed here, one after the other.',
    DISMISS_ALL: 'Dismiss all',
    DISMISS_ALL_TITLE: 'Hide every row listed here until the project is opened again. The demos stay as they are.',
    // The garbage-can button on a No camera row: its tooltip and label.
    REMOVE_TITLE: 'Remove from project',
    REMOVE_ALL: 'Remove all',
    REMOVE_ALL_TITLE: 'Take every demo listed here out of the queue and the project. The files on disk are not touched.',
    removeConfirm: (name) => `Remove ${name} from the project? It has work on it (marks, notes, captures). The file stays on disk.`,
    removeAllConfirm: (count, tracked) => `Remove ${count} demo${count === 1 ? '' : 's'} from the project?`
      + `${tracked > 0 ? ` ${tracked} ${tracked === 1 ? 'has' : 'have'} work on ${tracked === 1 ? 'it' : 'them'} (marks, notes, captures).` : ''} The files stay on disk.`,
    DISMISS: '×',
    DISMISS_TITLE: 'Hide this until the project is opened again. The demo stays as it is.',
    splitProblem: (maps) => `${maps} maps in one file, only the first is used`,
    repairProblem: 'Damaged partway, it plays only up to the first gap',
    CAMERA_PROBLEM: 'No camera data, a capture or preview of it shows a frozen camera',
    NO_ACTION_TITLE: 'Nothing can fix this: the file holds no view of the player.',
    // Names every demo file, so the question says which demos it means.
    groupProblem: ({ player, map, server, sure }) => `${sure ? 'Look like' : 'May be'} one half of a match`
      + ` (${player || 'unknown player'}, ${map}${server ? `, ${server}` : ''})`
      + `${sure ? '' : ', going by the server clock alone'}`,
    GROUP_NEVER_TITLE: 'Never offer to group these demos again. Right-click one in the queue to group them later.',
    GROUP_TITLE: 'Keep these demos together as one half in the queue. The files stay as they are.',
    // Activity log (#873): counts, not lists.
    shownLog: (demos, counts) => `[attention] ${demos} demos need attention: ${Object.entries(counts).map(([k, n]) => `${n} ${k}`).join(', ') || 'nothing'}`,
    openedLog: (rows) => `[attention] Review & fix opened with ${rows} rows`,
    dismissedLog: (kind, name) => `[attention] dismissed ${kind}: ${name}`,
    allStartLog: (what, n) => `[attention] ${what} all: ${n} demos`,
    allEndLog: (what, { done, failed, cancelled, skipped, total }, ms) => `[attention] ${what} all done: ${done} of ${total} ${what.toLowerCase()}${what === 'Split' ? '' : 'ed'}, ${failed} failed, ${cancelled} cancelled, ${skipped} skipped, in ${Math.round(ms / 1000)} s`,
    allFailedLog: (what, name, err) => `[attention] ${what} all: ${name} failed: ${err}`,
    allFailedToast: (what, name) => `${what} all: ${name} could not be ${what === 'Split' ? 'split' : 'repaired'}. The rest went on.`,
    dismissAllLog: (kind, n) => `[attention] dismissed all ${kind}: ${n} rows`,
    removeLog: (name) => `[attention] removed ${name} from the project`,
    removeAllStartLog: (n, tracked) => `[attention] Remove all: ${n} demos, ${tracked} with work`,
    removeAllEndLog: (removed, n) => `[attention] Remove all done: ${removed} of ${n} removed`,
  },
};
