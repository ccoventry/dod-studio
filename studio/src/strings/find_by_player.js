// strings/find_by_player.js: the app's text for Find by Player (#2061), the
// search for every demo a player is in, opened from the Capture queue.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

/** "1 demo" / "3 demos". */
const demos = (n) => `${n} demo${n === 1 ? '' : 's'}`;

export const FIND_BY_PLAYER_STRINGS = {
  FIND_BY_PLAYER: {
    BUTTON: '+ Find by Player',
    BUTTON_TITLE: 'Find every demo a player is in, by SteamID or name, and add the ones this project does not hold yet.',
    TITLE: 'Find by Player',
    INTRO: 'Paste a SteamID (any form) or type part of a name, pick the folders, and search. Each demo is read once; later searches of the same folders are quick.',
    QUERY_LABEL: 'Player',
    QUERY_PLACEHOLDER: 'STEAM_0:1:2345, 7656… or part of a name',
    KIND_RECORDED: 'POV demos they recorded',
    KIND_IN_HLTV: 'HLTV demos they are in',
    KIND_IN_POV: "Other players' POV demos they are in",
    FOLDERS_LABEL: 'Folders (subfolders included)',
    FOLDERS_EMPTY: 'No folders yet: add one.',
    ADD_FOLDER_BUTTON: 'Add Folder…',
    ADD_FOLDER_DIALOG_TITLE: 'Add a Folder to Search',
    REMOVE_FOLDER_TITLE: 'Leave this folder out',
    CLOUD_LABEL: 'Also read demos stored only in the cloud (downloads each one)',
    SEARCH_BUTTON: 'Search',
    CANCEL_BUTTON: 'Cancel',
    CLOSE_BUTTON: 'Close',
    OPEN_BUTTON: 'Open',
    SELECT_NEW_BUTTON: 'Select all not in project',
    SELECT_NEW_TITLE: 'Demos with only some of their Split Maps pieces in the project, or held at another length, are left for you to tick.',
    HEADER_TYPE: 'Type',
    HEADER_MAP: 'Map',
    HEADER_LENGTH: 'Length',
    HEADER_AS: 'Their name',
    HEADER_FILE: 'File',
    HEADER_IN_PROJECT: 'In project',
    /** The Same match column (#2119): rows of one match, both halves and every recorder, sit together and share a number. */
    HEADER_MATCH: 'Same match',
    matchLabel: (n) => `Match ${n}`,
    MATCH_TITLE: 'Recordings of one match: the same map, server and players. Its HLTV and POV demos, both halves, are listed together, first half first. A quick match from each demo\'s start, before any scan: the queue\'s Group by: Match, after a scan, is the full one.',
    /** The legend above the table, shown when a search lists one. */
    MATCH_LEGEND: 'Rows with the same Match number are recordings of one match (the same map, server and players). The coloured bar on the left of those rows only tells two matches next to each other apart: light blue and grey take turns. The colour means nothing else. A rematch gets its own number unless it was played straight after on the same server.',
    MATCH_BAND_TITLE: 'Rows with this bar are one match. Light blue and grey only alternate to tell neighbouring matches apart.',
    /** The Type cell: the searched player's own POV demo, someone else's POV demo they are in, an HLTV demo. */
    TYPE_POV: 'POV',
    TYPE_OTHER_POV: 'Other POV',
    TYPE_HLTV: 'HLTV',
    /** The tooltip on an Other POV cell. */
    recordedByTitle: (name) => `Recorded by ${name}`,
    /** Screen-reader names for the tick column header and each row's checkbox. */
    TICK_HEADER_LABEL: 'Add to project',
    tickRowLabel: (file) => `Add ${file} to the project`,
    IN_PROJECT_YES: 'Yes',
    /** The In project cell of a demo whose Split Maps pieces the project holds instead (#2076). */
    IN_PROJECT_SPLIT_PIECES: 'Split pieces in project',
    IN_PROJECT_SPLIT_PIECES_TITLE: 'The project holds the Split Maps piece of every map in this demo, so it is not added again.',
    /** A demo with only some of its maps' pieces in the project: it can still be ticked (adds the whole demo). */
    splitPiecesSome: (have, of) => `Split pieces in project (${have} of ${of} maps)`,
    SPLIT_PIECES_SOME_TITLE: 'The project holds the Split Maps pieces of only some of this demo\'s maps. Tick it to add the whole demo.',
    /** A demo the project holds only at another length: a trim or cut of the same recording (#2075). It can still be ticked. */
    IN_PROJECT_OTHER_LENGTH: 'Other length in project',
    IN_PROJECT_OTHER_LENGTH_TITLE: 'The project holds a trim or cut of this recording, not this file. Tick it to add this length too.',
    LENGTH_UNKNOWN: '?',
    NO_RESULTS_ROW: 'No demos found yet.',
    NEED_QUERY: 'Type a SteamID or part of a name first.',
    NEED_KIND: 'Tick at least one kind of demo.',
    NEED_FOLDER: 'Add at least one folder to search.',
    STARTING: 'Starting…',
    CANCELLING: 'Cancelling…',

    /** The progress line for a step of the search (native::player_search). */
    listingLine: (found) => `Looking for demos… ${demos(found)} found`,
    keyingLine: (done, total) => `Checking demos ${done} / ${total}`,
    readingLine: (done, total, mbDone, mbTotal) =>
      `Reading demos ${done} / ${total} (${mbDone} of ${mbTotal} MB)`,
    /** A row's tooltip on its other copies. */
    copiesTitle: (paths) => `Also at:\n${paths.join('\n')}`,
    /** "+2 copies" after a row's file name. */
    copiesNote: (n) => ` (+${n} cop${n === 1 ? 'y' : 'ies'})`,
    /** "+1 other length" after a row's file name: trims and cuts of the same recording (#2075). */
    otherLengthsNote: (n) => ` (+${n} other length${n === 1 ? '' : 's'})`,
    /** A row's tooltip on its other lengths, one `{ length, path }` a line. */
    otherLengthsTitle: (items) => `Same recording at other lengths:\n${items.map((o) => `${o.length}  ${o.path}`).join('\n')}`,
    /** The line under the table once a search ends. */
    summaryLine: ({ matches, notInProject, found, copies, otherLengths = 0, sameMatches = 0, fromCache, readNow, startsRead = 0, startsUnread = 0, inCloud, unreadable, testDemos = 0, notFound = [], seconds, cancelled }) => {
      const parts = [
        `${cancelled ? 'Cancelled' : 'Done'} in ${seconds}: ${demos(matches)} found, ${notInProject} not in this project`,
        `${demos(found)} searched`,
      ];
      if (copies > 0) parts.push(`${copies} cop${copies === 1 ? 'y' : 'ies'} of the same demo skipped`);
      if (otherLengths > 0) parts.push(`${otherLengths} other length${otherLengths === 1 ? '' : 's'} of a listed recording shown in its row`);
      if (sameMatches > 0) parts.push(`${sameMatches} match${sameMatches === 1 ? '' : 'es'} with more than one recording listed together`);
      parts.push(`${fromCache} known, ${readNow} read now`);
      if (startsRead > 0) parts.push(`${startsRead} start${startsRead === 1 ? '' : 's'} read for the new grouping`);
      if (startsUnread > 0) parts.push(`${startsUnread} start${startsUnread === 1 ? '' : 's'} could not be read, tried again next search`);
      if (inCloud > 0) parts.push(`${inCloud} demo file${inCloud === 1 ? '' : 's'} left in the cloud`);
      if (unreadable > 0) parts.push(`${unreadable} unreadable`);
      if (testDemos > 0) parts.push(`${testDemos} test demo${testDemos === 1 ? '' : 's'} left out`);
      if (notFound.length > 0) parts.push(`not found or could not be opened, so not searched: ${notFound.join(', ')}`);
      return `${parts.join(' · ')}.`;
    },
    addButton: (n) => (n > 0 ? `Add ${demos(n)} to Project` : 'Add to Project'),
    failedLine: (err) => `The search failed: ${err}`,
    /** A search that ended while the window was closed. */
    endedToast: (n, cancelled) =>
      `Find by Player ${cancelled ? 'was cancelled' : 'is done'}: ${demos(n)} found.`,
    addedToast: (n) => `Adding ${demos(n)} to the project…`,
    /** Activity log lines (the search's own start and end are logged by the backend). */
    addLog: (n) => `[find by player] adding ${demos(n)} to the project`,
  },
};
