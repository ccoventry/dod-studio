// strings/clips_page.js: the app's text for the new look's Clips page (clips_page.js
// and the files it draws with). What it shares with the Render tab and Highlight
// Details stays in render.js and highlights.js.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted, plural } from '../plural.js';

const clipCount = (n) => counted(n, 'clip', 'clips');

export const CLIPS_PAGE_STRINGS = {
  CLIPS_PAGE: {
    // The header
    TABS_LABEL: 'Clips by status',
    TAB_ALL: 'All',
    EXPORT: 'Export',
    EXPORT_MENU_LABEL: 'Export',
    MORE_LABEL: 'More for clips and takes',

    // The main button and its menu
    RUN_BOTH: 'Capture and render',
    RUN_CAPTURE: 'Capture',
    RUN_RENDER: 'Render',
    RUN_BOTH_TEXT: 'Captures the ticked clips in the game, then renders them.',
    RUN_CAPTURE_TEXT: 'Captures the ticked clips in the game. Render them later.',
    RUN_RENDER_TEXT: 'Renders the ticked clips that are captured and not rendered yet. No game needed.',
    RUN_MENU_LABEL: 'What the button does',
    runLabel: (label, count, again) => `${label}, ${clipCount(count)}${again ? `, ${again} again` : ''}`,
    /** What starts, on the button of the question that comes first (capture_needs.js). */
    runNow: (label, count) => `${label} ${clipCount(count)}`,
    runAgain: (n) => `${n} again`,
    capturesAgain: (n, total) => (n === total
      ? `${plural(n, 'The ticked clip was captured already, and is captured again as a new take', `All ${n} ticked clips were captured already, and are captured again as new takes`)}.`
      : `${n} of the ${total} ticked clips ${plural(n, 'was captured already, and is captured again as a new take', 'were captured already, and are captured again as new takes')}.`),
    RENDER_WHILE_CAPTURING: 'Start rendering while the game captures',
    RUNNING: 'A capture batch is running. Its Stop buttons are over the list.',
    TICK_FIRST: 'Tick a clip first.',
    ENDING: 'The last batch is still ending: its takes are being checked.',
    CHECKING: 'Studio is checking the demos and settings first.',
    NOTHING_TO_RENDER: 'Tick a clip that is captured and not rendered yet.',
    TICKED_TAKE_DELETED: 'The take of a ticked clip was deleted. Capture the clip again, or put the take back and press Scan for Takes.',
    // Takes in the render list that nothing renders yet and the button isn't asked for.
    waitingAsksFirst: (n) => `The render list has ${counted(n, 'other take', 'other takes')} waiting. Studio asks whether to render ${plural(n, 'it', 'them')} too.`,
    waitingRenderToo: (n) => `The render list has ${counted(n, 'other take', 'other takes')} waiting. ${plural(n, 'It renders', 'They render')} too.`,
    waitingHoldsUp: (n) => `The render list has ${counted(n, 'other take', 'other takes')} waiting. These clips render only once ${plural(n, 'it is', 'they are')} rendered or cancelled there.`,

    // Search and filters
    SEARCH_PLACEHOLDER: 'Search clips',
    SEARCH_TITLE: 'Finds clips by name, demo, map, player, weapon or note',
    RECORDED_BY: 'Recorded by',
    ANYONE: 'anyone',
    DEMO: 'Demo',
    ALL_DEMOS: 'all demos',
    SORT: 'Sort',
    SORT_DEMOS: 'demo order',
    SORT_NAME: 'name',
    SORT_KILLS: 'most kills',
    SORT_TAKE: 'newest take',
    SORT_STATUS: 'status',
    CLEAR_FILTERS: 'Clear filters',

    // The tick bar
    TICK_BAR_LABEL: 'Ticked clips',
    TICK_ALL: 'Tick every clip shown',
    NONE_TICKED: 'None ticked',
    // The room the ticked clips' capture needs, and what its drives have.
    roomNeeded: (size) => `Needs ${size}`,
    roomFree: (size) => `${size} free`,
    ticked: (ticked, total, hidden) => `${ticked} of ${total} ticked${hidden ? `, ${hidden} hidden` : ''}`,
    TICK_MENU: 'Tick…',
    TICK_MENU_LABEL: 'Tick clips by status',
    TICK_PENDING: 'Pending',
    TICK_CAPTURED: 'Captured, not rendered',
    TICK_RENDERED: 'Rendered',
    TICK_RENDERED_DAY: 'Rendered over a day ago',
    TICK_RENDERED_WEEK: 'Rendered over a week ago',
    TICK_RENDERED_MONTH: 'Rendered over a month ago',
    TICK_MENU_TITLE: 'Adds these to the ticks, of the clips shown',
    TICK_NONE_LIKE_IT: 'None of the clips shown.',
    tickedMore: (n) => (n ? `Ticked ${counted(n, 'more clip', 'more clips')}.` : 'They were ticked already.'),
    UNTICK_ALL: 'Untick all',
    UNTICK_ALL_TITLE: 'Unticks every clip, hidden ones too',
    unticked: (n) => `Unticked ${clipCount(n)}.`,
    UNDO: 'Undo',
    DELETE_TAKES: 'Delete takes…',
    DELETE_TAKES_TITLE: 'Moves every take of the ticked clips to the Recycle Bin. Asks first, with their size.',
    NEEDS_TICK_WITH_TAKE: 'Tick a clip with a take first.',
    NEEDS_SCAN: 'Press Scan for Takes first, so Studio knows what is on the disk.',

    // A clip's row
    COLUMNS: { CLIP: 'Clip', DEMO: 'Demo', TIME: 'Time', KILLS: 'Kills', STATUS: 'Status' },
    LIST_LABEL: 'Clips',
    tick: (name) => `Tick ${name}`,
    TICK_TITLE: 'Take this clip in the next batch',
    moreFor: (name) => `More for ${name}`,
    killRange: (first, last, total) => (first === last ? `Kill ${first} of ${total}` : `Kills ${first}–${last} of ${total}`),
    weaponCount: (weapon, count) => `${weapon} ×${count}`,
    takeOf: (name, day) => `${name} · ${day}`,
    rendering: (percent) => `Rendering, ${percent}%`,
    STARTING: 'Looking for the take…',
    WAITING: 'Waiting to render',
    RENDER_FAILED: 'Render failed',
    RENDER: 'Render',
    RENDER_AGAIN: 'Render again',
    CANCEL_RENDER: 'Cancel render',
    CAPTURE_ONE: 'Capture',
    CAPTURE_AGAIN: 'Capture again',
    CAPTURE_ONE_TITLE: 'Captures just this clip, with every check a batch makes. The ticks stay as they are.',
    PLAY: 'Play',
    PLAY_TITLE: "Opens the finished video in the PC's own player. A big ProRes file may not play smoothly there.",
    SHOW_VIDEO: 'Show in folder',
    SHOW_VIDEO_TITLE: 'Shows the finished video in its folder',
    VIDEO_GONE: "The video isn't where it was saved. Find Moved Videos, under ⋯ at the top, looks for it.",
    SHOW_LOG: 'Show render log',
    OPEN_TAKE: 'Open take folder',
    SHOW_IN_DEMOS: 'Show in Demos',
    DELETE_TAKE: 'Move take to Recycle Bin…',
    DELETE_TAKE_TITLE: 'Asks first, with its size',
    TAKE_IN_RENDER: 'This take is rendering.',
    BLENDER_TAKE: 'This take was made for Blender. The Blender page renders it.',
    NO_TAKE: 'This clip has no take yet.',
    TAKE_DELETED: 'Its take was deleted. Capture it again, or put the take back and press Scan for Takes.',
    NO_VIDEO: 'This clip has no finished video yet.',
    // In the question before takes are deleted.
    takesWithoutVideo: (n, total) => (total === 1
      ? 'This take has no finished video.'
      : `${n} of these ${total} takes ${plural(n, 'has', 'have')} no finished video.`),
    // `names`: some of them, `n` how many in all.
    alsoLoseTheirTake: (names, n) => {
      const more = n - names.length;
      const list = [...names, ...(more ? [`${more} more`] : [])].join(', ');
      return `${plural(n, 'Another clip loses its', `${n} other clips lose their`)} take too${names.length ? `: ${list}` : ''}.`;
    },
    // Beside the open clip's review mark.
    REVIEW: 'Review',
    STATUS: 'Status',
    TAKE_PICTURE_TITLE: 'Nine frames across the take',

    // Under the list
    // Then the rows that are no clip: `skipped` listed for their takes, `left` unticked
    // or skipped here and listed until the page is left.
    clipsShown: (shown, total, { skipped, left }) => {
      const all = clipCount(total);
      const rest = [skipped && `${skipped} skipped with a take`, left && `${left} you took out just now`].filter(Boolean);
      return [shown === total ? all : `${shown} shown of ${all}`, ...rest].join(', ');
    },
    RENDER_LIST: 'Render list',
    renderList: (n) => (n ? `Render list · ${n}` : 'Render list'),
    RENDER_LIST_TITLE: 'Every take that was found, with its render settings, speed, size and history',
    BACK_TO_CLIPS: 'Back to the clips',
    ADD_CLIPS: '+ Add clips from Demos',
    ADD_CLIPS_TITLE: 'Opens Demos. A highlight you mark Keep or tick there is a clip here.',
    EMPTY: 'No clips yet. In Demos, mark a highlight Keep or tick it, and it shows here.',
    NONE_MATCH: 'No clip matches the search and filters.',

    CAPTURE_ONE_LOG: 'Clips page: capturing one clip alone, whatever is ticked.',

    // render_takes.js
    renderStartToast: (n) => `Looking for ${counted(n, 'take', 'takes')} to render…`,
    // The render list has takes of other clips waiting, which Start would render too.
    OTHERS_WAITING_TITLE: 'Other takes are waiting',
    othersWaiting: (n) => `The render list has ${counted(n, 'take', 'takes')} of other clips waiting to render. Render ${plural(n, 'it', 'them')} too?`,
    othersWaitingFooter: (n) => `If not, ${plural(n, 'it stays', 'they stay')} in the render list as cancelled, and can be rendered later. No take is deleted.`,
    renderOnly: (n) => `Only the ${plural(n, 'one', String(n))} I picked`,
    renderAll: (n) => `Render all ${n}`,
    renderNotFound: (n, total) => (n === total
      ? `Nothing to render: no take that can be rendered was found in ${plural(n, 'its folder', 'their folders')}.`
      : `${n} of ${total} takes ${plural(n, "wasn't", "weren't")} found, so ${plural(n, "it won't", "they won't")} render.`),
    renderStartLog: (n) => `Clips page: rendering ${counted(n, 'take', 'takes')}.`,
    renderEndLog: (n, ms) => `Clips page: ${counted(n, 'take', 'takes')} queued to render in ${ms} ms.`,
    RENDER_CALLED_OFF_LOG: 'Clips page: the render was called off at the question about the other takes.',
    renderFailedLog: (err) => `Clips page: the renders were not started: ${err}`,
    SKIP_LOST: "A take set to Skip can't be kept as captured any more, so Skip is off for it.",
    skipLostLog: (takeKey, err) => `Clips page: Skip could not be set again on ${takeKey}: ${err}`,
    tickLog: (n) => `Clips page: ${clipCount(n)} ticked with the Tick menu.`,
    untickLog: (n) => `Clips page: ${clipCount(n)} unticked with Untick all.`,
  },
};
