// strings/workspace.js: the app's text for the workspace: sessions, the demo queue, teams and the project file.
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { withCommas } from '../number_text.js';
import { counted, plural } from '../plural.js';
import { mapNames } from '../several_maps.js';
import { leftOutNote, restSetAside } from './set_aside.js';

// The search for a moved demo ran out of time (or entries) before it had
// looked everywhere (#1376): said wherever the search's answer is.
const SEARCH_STOPPED_NOTE = 'The search for it stopped early, so a copy may be in a folder it did not reach. Use Locate… to pick the file.';

// A new demo left out of the queue as an identical copy of a row that can't
// stand for it (queue_swap.js's COPY_UNUSED).
const COPY_UNUSED_WHY = { left: ', which is no longer in the queue', 'file-missing': ', whose own file is missing', original: ' itself' };
const identicalCopyText = ({ file, row, why }) => `${file} is an identical copy of ${row}${COPY_UNUSED_WHY[why]}`;
const USE_THESE_FILES = 'Use these files';

export const WORKSPACE_STRINGS = {
  WORKSPACE: {
    SCAN_PANEL_TITLE: 'Directory Scan & Management',
    ADD_FILES_BUTTON: '+ Add Demo Files',
    ADD_FOLDER_BUTTON: '+ Add Folder',
    // #531: beside + Add Folder; also what a dropped folder follows.
    INCLUDE_SUBFOLDERS_LABEL: 'Include subfolders',
    INCLUDE_SUBFOLDERS_TITLE: "Ticked: + Add Folder also reads the demos in the folder's subfolders, up to 6 levels down. Unticked: only the demos directly in the folder.",
    CANCEL_SCAN_BUTTON: 'Cancel Scan',
    CANCEL_SCAN_TITLE: 'Cancel the running directory scan',
    SCAN_STATUS_READY: 'Ready',
    MASTER_QUEUE_TITLE: 'Master Demo Queue',
    SEARCH_PLACEHOLDER: 'Search filename or map...',
    FILTER_ROW_LABEL: 'Filters',
    // #174: demos you can capture a player from (POV demos they recorded).
    PLAYER_FILTER_ALL: 'All players',
    PLAYER_FILTER_TITLE: 'Show only the POV demos this player recorded, so every highlight in the list is theirs. Each entry groups every name the player used.',
    // #54: the Master Queue's quick filters.
    KILLS_FILTER_TITLE: 'Hide demos where the recording player got no kills, no highlight of two or more kills, or no headshot. A demo scanned before headshots were read shows none until it is scanned again.',
    KILLS_FILTER_ALL: 'All demos',
    KILLS_FILTER_WITH_KILLS: 'With kills',
    KILLS_FILTER_MULTI_KILL: 'With a multi-kill',
    KILLS_FILTER_HEADSHOT: 'With a headshot',
    OWNER_ONLY_LABEL: 'POV only',
    OWNER_ONLY_TITLE: 'Hide demos where no single recording player could be found. Their highlights list every player in the match.',
    // #127: the demos with the bookmark badge (isDemoTracked).
    TRACKED_ONLY_LABEL: 'Tracked only',
    TRACKED_ONLY_TITLE: 'Show only the demos with the bookmark: a highlight with a status, a review mark, a note, a clip name or a narrowed kill range. The demo open in Highlight Details stays listed until you open another.',
    TRACKED_ONLY_NONE_TITLE: 'No demo is tracked yet. Give a highlight a status, a review mark, a note, a clip name or a narrowed kill range to use this.',
    // #685, #823: the queue grouped by match, player, map, ..., with a header line per group.
    GROUP_BY_LABEL: 'Group by:',
    GROUP_BY_TITLE: 'Show the queue in groups, each under a line with its counts. Only the order changes: '
      + 'the same demos stay shown. Review highlights plays them in this order; the bulk actions work as before.\n'
      + 'Match puts the demos of one match together: the HLTV demo and every POV of each half. '
      + 'Which match and half a demo is comes from what it recorded (the players, their sides, the kills and the chat), never from its file name. '
      + 'The same numbers feed {match} and {half} in clip names.\n'
      + 'Player groups POV demos by who recorded them. Date is the day the demo file was last changed.',
    GROUP_BY_NONE: 'None',
    GROUP_BY_MATCH: 'Match',
    GROUP_BY_PLAYER: 'Player',
    GROUP_BY_MAP: 'Map',
    GROUP_BY_FOLDER: 'Folder',
    GROUP_BY_DATE: 'Date',
    GROUP_BY_TYPE: 'Demo type',
    // The queue's Sort by dropdown (queue_sort_by.js).
    SORT_BY_LABEL: 'Sort by:',
    SORT_BY_TITLE: 'The order of the demos in the queue, inside each group when Group by is on. Only the order changes: '
      + 'the same demos stay shown. Review highlights plays them in this order; the bulk actions work as before.\n'
      + 'Order added is the order the demos went into the queue. Newest and Oldest go by the day the demo file was last changed.',
    SORT_BY_ADDED: 'Order added',
    SORT_BY_NAME: 'Name',
    SORT_BY_NEWEST: 'Newest first',
    SORT_BY_OLDEST: 'Oldest first',
    SORT_BY_HIGHLIGHTS: 'Most highlights',
    groupHeader: (label, demos, highlights) =>
      `${label} · ${demos} demo${demos === 1 ? '' : 's'}, ${highlights} highlight${highlights === 1 ? '' : 's'}`,
    GROUP_HLTV: 'HLTV demos',
    GROUP_POV: 'POV demos',
    GROUP_NO_RECORDER: 'No recording player found',
    GROUP_NO_MAP: 'Map not known',
    GROUP_NO_DATE: 'Date not known',
    GROUP_NO_TYPE: 'Demo type not known',
    groupDateTitle: (day) => `Demo files last changed on ${day}`,
    groupingStatus: (done, total) => (total > 0 ? `Grouping by match: ${done} of ${total}` : 'Grouping by match…'),
    matchHeader: (number, map, teams, halves) => [`Match ${number}`, map, teams, halves].filter(Boolean).join(' · '),
    matchTeams: (a, b) => `${a || '?'} vs ${b || '?'}`,
    matchHalfCount: (half, count) => `${half ? `h${half}` : 'half unknown'}: ${count} demo${count === 1 ? '' : 's'}`,
    UNGROUPED_HEADER: 'Not in a match: these demos could not be read',
    halfTooltip: (detail) => `What decided the half: ${detail}`,
    SEARCH_CLEAR_TITLE: 'Clear the search (Esc)',
    CLEAR_UNTRACKED_BUTTON: 'Clear Untracked',
    CLEAR_UNTRACKED_TITLE: 'Remove demos with no Pending/Captured/Rendered status, notes, or edited kill range. Tracked demos are kept. Only affects demos matching the current search.',
    CLEAR_SELECTED_BUTTON: 'Clear Selected',
    CLEAR_SELECTED_TITLE_DEFAULT: 'Check one or more rows first.',
    CLEAR_ALL_BUTTON: 'Clear All',
    CLEAR_ALL_TITLE_TOOLTIP: 'Remove every demo matching the current search — the whole queue if search is empty.',
    SELECT_ALL_CB_TITLE: 'Select/deselect all visible demos',
    // A group heading's own box (#2063) and a shift-click over a range of rows (#2064).
    ROW_CHECK_TITLE: 'Tick this demo. Shift-click another box to tick or untick every demo between the two.',
    rowCheckLabel: (demoName) => `Select ${demoName}`,
    HEADING_CHECK_TITLE: 'Tick or untick every demo shown in this group',
    headingCheckLabel: (heading) => `Select every demo in ${heading}`,
    headingCheckLog: (heading, count, ticked) => `[queue] Group box: ${ticked ? 'ticked' : 'unticked'} ${counted(count, 'demo', 'demos')} under "${heading}"`,
    rangeCheckLog: (count, ticked) => `[queue] Shift-click: ${ticked ? 'ticked' : 'unticked'} ${counted(count, 'demo', 'demos')} in a row`,
    TABLE_HEADER_DEMO_FILE: 'Demo File',
    TABLE_HEADER_HIGHLIGHTS: 'Highlights',
    TABLE_HEADER_SELECTED: 'Selected',
    // One cell each of coloured counts, legend letters under the name.
    TABLE_HEADER_STATUS: 'Status',
    TABLE_HEADER_STATUS_TITLE: 'How many of the demo\'s highlights are Pending / Captured / Rendered (P / C / R), each in its status colour. Hover a row for the numbers in words.',
    TABLE_HEADER_REVIEW: 'Review',
    TABLE_HEADER_REVIEW_TITLE: 'How many of the demo\'s highlights have no Review mark yet / Keep / Maybe / Skip (– / K / M / S), each in its colour. Hover a row for the numbers in words.',
    COUNT_LABELS: { Pending: 'Pending', Captured: 'Captured', Rendered: 'Rendered', Unmarked: 'not reviewed', Keep: 'Keep', Maybe: 'Maybe', Skip: 'Skip' },
    COUNT_LETTERS: { Pending: 'P', Captured: 'C', Rendered: 'R', Unmarked: '–', Keep: 'K', Maybe: 'M', Skip: 'S' },
    TABLE_HEADER_ACTIONS: 'Actions',
    TABLE_EMPTY_NO_DEMOS: "No demos scanned yet. Use '+ Add Demo Files' or '+ Add Folder' to get started.",
    TABLE_EMPTY_NO_DEMOS_IN_DIRS: 'No demos found in specified directories.',
    TABLE_EMPTY_NO_MATCH_SEARCH: 'No demos match your search and filters.',
    DEMO_LIST_FOOTER_DEFAULT: 'Loaded Demos: 0 | Total Highlights: 0',
    demoListFooter: (loaded, highlights) => `Loaded Demos: ${loaded} | Total Highlights: ${highlights}`,
    // The totals row under the queue's header (queue_totals.js).
    totalsLabel: (shown, queued) => (shown === queued
      ? `Total: ${shown} demo${shown === 1 ? '' : 's'}`
      : `Total: ${shown} of ${counted(queued, 'demo', 'demos')}`),
    TOTALS_TITLE: 'Totals of the demos listed below, with the search and filters applied. Hover Status or Review for the numbers in words.',
    // #21: a project demo that is not at its saved path.
    MISSING_BADGE: 'missing',
    missingBadgeTitle: (path) => `Not found at ${path}. Use Locate to point at where it is now, or remove it from the queue.`,
    LOCATE_DEMO_BUTTON: 'Locate…',
    LOCATE_DEMO_TITLE: 'Pick where this demo is now',
    USE_FOUND_COPY_BUTTON: 'Use found copy',
    useFoundCopyTitle: (path) => `A matching file was found at ${path}. Click to use it.`,
    REMOVE_DEMO_TITLE: 'Remove demo from queue',
    // #217: a queued demo that recorded more than one map.
    multiMapSplitButton: (count) => `${count} maps · Split`,
    multiMapSplitTitle: (maps) => `This demo recorded ${maps.length} maps (${mapNames(maps)}). `
      + 'Its highlights and captures use the first map only; the maps after it are left out. '
      + 'Click to split it: each map of a minute or more becomes a demo of its own in the queue, in place of this one. The file itself is kept.',
    MULTI_MAP_ALREADY_SPLIT: 'Already split',
    // Beside "Already split" on a queued demo (#1735): its maps were split
    // next to it, but the demo is still queued in their place.
    MULTI_MAP_ADD_PIECES: 'Add its maps',
    multiMapAddPiecesTitle: (files) => `Put the maps already split next to this demo (${files.join(', ')}) in its place in the queue, keeping the highlights' marks, notes and status. Nothing is split again.`,
    multiMapAlreadySplitTitle: (maps, files) => `This demo recorded ${maps.length} maps (${mapNames(maps)}), already split next to it: `
      + `${files.join(', ')}. This row uses the first map only.`,
    MULTI_MAP_SPLITTING: 'This demo is being split.',
    // #2137: a remove refused while a Split or Repair of the demo runs.
    removeWhileSplitRefused: (name) => `"${name}" stays in the queue while it is being split or its maps are added. Remove it once that ends.`,
    removeWhileRepairRefused: (name) => `"${name}" stays in the queue while it is being repaired or its repair is added. Remove it once that ends.`,
    removeWhileJobsRefused: (count) => `${count} demos stay in the queue while they are being split or repaired. Remove them once that ends.`,
    // Open Project, Open Recent, an open from Explorer and New Session
    // refused while a queued demo's job runs (#2262, queue_demo_jobs.js).
    projectWhileSplitRefused: (name) => `"${name}" is being split or its maps are added: this project stays open until that ends.`,
    projectWhileRepairRefused: (name) => `"${name}" is being repaired or its repair is added: this project stays open until that ends.`,
    projectWhileRepairSplitRefused: (name) => `"${name}" is being repaired and split: this project stays open until that ends.`,
    projectWhileJobsRefused: (count) => `${counted(count, 'demo is', 'demos are')} being split or repaired: this project stays open until that ends.`,
    // The same, between two demos of a Split all or Repair all run.
    projectWhileSplitAllRefused: 'Split all is running: this project stays open until it ends.',
    projectWhileRepairAllRefused: 'Repair all is running: this project stays open until it ends.',
    // A Split or Repair asked for while Rescan Recent Sessions opens other
    // sessions (#2262): it would end in another session.
    demoJobWhileRescanRefused: (name) => `"${name}" can't be split or repaired while Rescan Recent Sessions runs. Try again once it ends.`,
    removeDemoConfirm: (name) => `Remove "${name}" from the queue? It has tracked work (a Pending/Captured/Rendered status, a note, or an edited kill range) that will be lost.`,
    trackedBadgeTooltip: (reasons) => `Tracked — has ${reasons.join(', ')}. Protected from Clear Untracked in Workspace mode.`,
    rowDeleteLog: (name, trackedNote) => `[queue] Row delete: removed "${name}"${trackedNote}`,
    TRACKED_NOTE_SUFFIX: ' (had tracked work; user confirmed)',
    REASON_STATUS: 'a Pending/Captured/Rendered status',
    REASON_NOTE: 'a note',
    REASON_CLIP_NAME: 'a typed clip name',
    REASON_REVIEW: 'a Keep/Maybe/Skip review mark',
    REASON_RANGE: 'an edited kill range',
    // set_aside.js: work whose highlights the last scan couldn't match.
    reasonSetAside: (n) => `work on ${counted(n, 'highlight', 'highlights')} its last scan couldn't match`,
    EMPTY_DASH: '—',
  },
  // ── Teams list (#445) — clan tags found in the project's demos ──────────
  TEAMS: {
    BUTTON: 'Teams',
    BUTTON_TITLE: "The clan tags found in this project's demos, and the team names clip names use for them",
    TITLE: 'Teams',
    INTRO: "Tags found in players' names, one per side of each demo. Type the name you want a team to go by, or pick another tag it is the same team as.",
    HEADER_TAG: 'Tag',
    HEADER_DEMOS: 'Demos',
    HEADER_SIDES: 'Played as',
    sides: (allied, axis) => `${allied} Allied, ${axis} Axis`,
    HEADER_NAME: 'Name',
    HEADER_SAME_AS: 'Same team as',
    SAME_AS_NONE: '—',
    EMPTY: 'No tags found yet. They appear once demos with tagged players are in the queue.',
    unreadNote: (count) => `${counted(count, 'demo', 'demos')} in the queue ${plural(count, 'was', 'were')} scanned before teams were read.`,
    READ_BUTTON: 'Read Their Teams',
    READ_BUTTON_TITLE: 'Scan those demos again. Statuses, notes and kill ranges are kept.',
    READING_BUTTON: 'Reading...',
    alsoTag: (tag) => `also ${tag}`,
    splitTitle: (tag) => `Split ${tag} back out into a team of its own`,
    CLOSE_BUTTON: 'Close',
  },
  // ── The project file's format, backup and newer-build notes (project_file.js, #1085) ──
  PROJECT_FILE: {
    MADE_WITH_NEWER: 'Made with a newer DoD Studio',
    NEWER_TITLE: 'This project was saved by a newer DoD Studio. Its new settings are kept when you save here, but not used.',
    NEEDS_COPY_TITLE: 'This project was saved by a newer DoD Studio that asks older builds not to save over it. Save makes a copy instead.',
    NEWER_SAVED_TOAST: 'This project was made with a newer DoD Studio: its new settings are kept, but not used here.',
    SAVE_COPY_DIALOG_TITLE: 'Save a copy',
    copyName: (stem) => `${stem} copy`,
    updatedToast: ({ clips, takesFound, takesNotFound }, backup) => {
      const takes = takesFound === null ? '' : `, ${takesFound} take${takesFound === 1 ? '' : 's'} found, ${takesNotFound} not found`;
      return `Updated: ${clips} clip${clips === 1 ? '' : 's'}${takes}. Backup: ${backup}`;
    },
    backupFailed: (path, err) => `Not saved: could not back up ${path} first: ${err}`,
    needsNewerBuild: (path) => `Not saved: ${path} needs a newer DoD Studio to save over it. Use Save a copy.`,
    newerOnDisk: (path) => `Not saved: a newer DoD Studio saved ${path} after you opened it, and saving here would erase what it added. Save a copy, or open the file again.`,
    writeFailed: (path, err) => `Not saved: could not write ${path}: ${err}`,
    notAProject: (name) => `${name} isn't a DoD Studio project, or it is damaged, so it wasn't opened. What was open before still is.`,
    otherVersionToast: (backup) => `This project's file was changed outside this window, most likely by a second DoD Studio window. Your version is saved, and the other one is kept as ${backup}`,
    otherVersionNote: (backup) => `It was saved at the same moment, most likely by another DoD Studio window: that version is kept as ${backup}`,
    CANT_CHECK: 'could not check whether the file is there',
    NO_BACKUP_NAME: 'no backup could be made without overwriting an earlier one',
    noMigrationStep: (schema) => `This build has no way to update a project from format ${schema}.`,
  },
  // Settings values this build can't read (settings_unread_notice.js, #1623).
  SETTINGS_UNREAD: {
    // The extra option of a select whose saved value this version doesn't offer.
    // `label` is the option in use; the saved value is the other version's.
    keptOption: (label, saved) => `${label} (in use; "${saved}" is saved by another version)`,
    // The control each setting that can fail to parse is shown by.
    LABELS: {
      obs_recording_quality: 'OBS recording quality',
      ffmpeg_capture_codec: 'Capture codec',
      update_channel: 'Update channel',
      render_codec: 'Render codec',
      finish_codec_obs: 'Finish clips codec (OBS)',
      finish_codec_video: 'Finish clips codec (direct to video)',
      finish_codec_frames: 'Finish clips codec (frames)',
      dem_open_target: '.dem files open in',
      review_covers: 'Review covers',
      review_order: 'Review order',
    },
    toast: (names, count) =>
      `${count === 1 ? 'A saved setting' : `${count} saved settings`} couldn't be read by this version and show${count === 1 ? 's' : ''} the default: ${names}. ${count === 1 ? 'It stays' : 'They stay'} in the settings file until you change ${count === 1 ? 'it' : 'them'}.`,
    // The whole settings file couldn't be read: a new install's settings (#1820), but for finishing clips
    // (#440) and render colours (#2128). The activity log names the file and its copy.
    RESET_TOAST:
      "Studio's settings file couldn't be read, so your settings were reset to a new install's, with Finish clips automatically off and render colours as in older versions. The activity log says where a copy of the old file is kept.",
  },
  // After a .json project loads (#528, project_convert.js).
  PROJECT_CONVERT: {
    TITLE: 'Switch to .dodstudio?',
    MESSAGE: 'Switch this project to the .dodstudio file type? It will open in DoD Studio when double-clicked. The file is renamed in its folder; nothing inside it changes.',
    SWITCH: 'Switch to .dodstudio',
    KEEP: 'Keep as .json',
    switchedToast: (name) => `Project switched to ${name}.`,
    failedToast: (err) => `The project stays as .json: ${err}`,
  },
  MAIN: {
    SELECT_CAPTURE_OUTPUT_DIR_TITLE: 'Select Capture Output Directory',
    SELECT_RENDER_EXPORT_DIR_TITLE: 'Select Render Export Directory',
    SAVE_PROJECT_SESSION_TITLE: 'Save Studio Project Session',
    SELECT_HLAE_EXE_TITLE: 'Select HLAE Executable (hlae.exe)',
    SELECT_HL_EXE_TITLE: 'Select Half-Life Executable (hl.exe)',
    SELECT_FFMPEG_EXE_TITLE: 'Select FFmpeg Executable (ffmpeg.exe)',
    SELECT_GOLDSRC_HOOKS_DLL_TITLE: 'Select GoldSrc Hooks DLL (dodstudio_goldsrc_hooks.dll)',
    SELECT_OBS_EXE_TITLE: 'Select OBS Executable (obs64.exe)',
    SELECT_DEMO_FILES_TITLE: 'Select Demo Files (.dem)',
    SELECT_DEMO_FOLDER_TITLE: 'Select Demo Folder',

    PROJECT_FILTER_NAME: 'DoD Studio Project',
    JSON_PROJECT_FILTER_NAME: 'JSON Project File',
    EXECUTABLE_FILTER_NAME: 'Executable',
    DLL_FILTER_NAME: 'DLL',
    CONFIG_FILTER_NAME: 'Config File',
    SELECT_MOVIE_CFG_TITLE: 'Select Movie Config',
    DEMO_FILES_FILTER_NAME: 'Demo Files',

    NOTHING_TO_SAVE: 'Nothing to save yet — add demo files or load a session first.',
    ALREADY_SAVED: 'Already saved — no changes since the last save.',
    projectSavedToast: (path) => `Project session saved successfully to ${path}`,
    NEW_SESSION_TOAST: 'Started a new session.',
    SAVE_PROJECT_ERROR: 'Error saving project session.',
    loadedDemosToast: (count) => `Loaded ${counted(count, 'demo', 'demos')} from project file`,
    // #21: demos a loaded project names that are no longer where it says.
    RELOCATE_DEMOS_TITLE: 'Demos have moved',
    RELOCATE_DEMOS_MESSAGE: 'These demos aren\'t at their saved location any more, but a matching file (same size, same start) was found for each. Hover one for its full path.',
    RELOCATE_DEMOS_QUESTION: 'Use the new locations?',
    relocateRenamed: (oldName, newName) => `${oldName} → ${newName}`,
    relocateFolder: (folder) => `now in ${folder}`,
    RELOCATE_CONFIRM: 'Use new locations',
    RELOCATE_CANCEL: 'Leave as missing',
    relocatedDemosToast: (count) => `Updated the location of ${count} moved ${plural(count, 'demo', 'demos')}.`,
    LOCATE_DEMO_DIALOG_TITLE: 'Where is this demo now?',
    LOCATE_MISMATCH_TITLE: 'Different file',
    locateMismatchMessage: (name, picked) =>
      `${picked} isn't the ${name} that was scanned (its size or start is different), so this row's highlights won't line up with it.\n\nReplace the row with ${picked}? It's scanned fresh with its own highlights, and this row's statuses and notes are dropped.`,
    LOCATE_MISMATCH_CONFIRM: 'Replace with this demo',
    LOCATE_OTHER_END_TITLE: 'This copy may be damaged',
    locateOtherEndMessage: (name, picked) =>
      `${picked} has the size and start of the ${name} that was scanned, but it ends differently. It may be a damaged copy, or one cut short.\n\nUse it anyway? This row's highlights, statuses and notes stay, but a highlight in a damaged part won't capture right.`,
    LOCATE_OTHER_END_CONFIRM: 'Use it anyway',
    // A row whose last scan was of a damaged file, or lacked highlights the
    // user marked: another file may well be the better one, so it is scanned.
    // `sameStart`: it has the size and start of that file, so it is the same
    // recording; another size or start can be another demo altogether.
    locateRescanTitle: (sameStart) => (sameStart ? 'Another copy of this demo' : 'Another file for this demo'),
    locateRescanMessage: (name, picked, { damaged, sameStart }) =>
      `${picked} isn't the same file as the ${name} this row was last scanned from, which ${damaged ? 'was damaged' : "couldn't be matched to all your marks"}.`
      + `${sameStart ? '' : " Its size or start is different, so use it only if it's the same recording, not another demo."}\n\nUse it? It's scanned in this row's place. Your marks, notes and kill ranges go to the highlights found in it, and the rest stay with the demo.`,
    LOCATE_RESCAN_CONFIRM: 'Scan it here',
    demosInUse: (names) => `${names.length === 1 ? names[0] : counted(names.length, 'demo', 'demos')} can't be pointed at another file now: a review is using ${plural(names.length, 'it', 'them')}, or a batch from before DoD Studio closed is still being checked. Try again once that is done.`,
    locateAlreadyQueued: (name) => `That file is already in the queue as ${name}. Pick this demo's own file, or remove one of the two rows first.`,
    missingDemosToast: (names, searchStopped = false) => {
      const shown = names.slice(0, 3).join(', ');
      const more = names.length > 3 ? ` and ${names.length - 3} more` : '';
      return `${counted(names.length, 'demo', 'demos')} in this project could not be found: ${shown}${more}. ${plural(names.length, 'Its', 'Their')} highlights can't be captured until ${plural(names.length, "it's", "they're")} back.${searchStopped ? ` ${SEARCH_STOPPED_NOTE}` : ''}`;
    },
    // Appended to a missing-demo toast when the search for a copy stopped early.
    SEARCH_STOPPED_NOTE,
    leftMissingToast: (names) => {
      const shown = names.slice(0, 3).join(', ');
      const more = names.length > 3 ? ` and ${names.length - 3} more` : '';
      return `Left ${names.length} moved ${plural(names.length, 'demo', 'demos')} as missing: ${shown}${more}. Each row has a Use found copy button.`;
    },
    USE_ALL_FOUND_COPIES: 'Use all found copies',
    // Queued demos whose files went while Studio was open (demo_file_recheck.js);
    // `found` of them have the same file found under another name or folder.
    demoFilesGoneToast: (names, found, searchStopped = false) => {
      const shown = names.slice(0, 3).join(', ');
      const more = names.length > 3 ? ` and ${names.length - 3} more` : '';
      const rows = names.length === 1 ? 'Its row has' : 'Each row has';
      const copy = found === 0 ? '' : ', or Use found copy where DoD Studio found the same file under another name';
      return `No longer where the queue says: ${shown}${more}. ${rows} Locate… to point at it again${copy}.${searchStopped ? ` ${SEARCH_STOPPED_NOTE}` : ''}`;
    },
    // Launch Preview, Review, Open in Demo Analyzer or Open Folder on a demo
    // whose file isn't there.
    demoFilesMissing: (names, found, searchStopped = false) => {
      const shown = names.slice(0, 3).join(', ');
      const more = names.length > 3 ? ` and ${names.length - 3} more` : '';
      const one = names.length === 1;
      return `Not found: ${shown}${more}. ${one ? 'It was' : 'They were'} renamed, moved or deleted. `
        + `Use Locate… on ${one ? 'its row' : 'their rows'} in the Master Demo Queue${found > 0 ? ', or Use found copy,' : ''} first.${searchStopped ? ` ${SEARCH_STOPPED_NOTE}` : ''}`;
    },
    foundCopiesGoneToast: (names) =>
      `Not used: ${names.join(', ')}. Since ${names.length === 1 ? 'it was' : 'they were'} found, the file${names.length === 1 ? '' : 's'} moved, changed or became another row's. Use Locate… to pick ${names.length === 1 ? 'it' : 'them'}.`,
    // #21: a scanned demo that is an identical copy of one already queued.
    identicalCopiesToast: (pairs) => {
      const shown = pairs.slice(0, 3).map(([copy, original]) => `${copy} (same as ${original})`).join(', ');
      const more = pairs.length > 3 ? ` and ${pairs.length - 3} more` : '';
      return `Skipped ${pairs.length} identical cop${pairs.length === 1 ? 'y' : 'ies'} of a demo already in the queue: ${shown}${more}.`;
    },
    // #1553: a protocol-47 original Studio kept beside its converted demo
    // (`<name>_p47.dem`) is never added: the converted demo plays in the game.
    keptOriginalsToast: (entries) => {
      const shown = entries.slice(0, 3).map(({ name, partner, queued }) => `${name} (${queued ? `${partner} is in the queue` : `add ${partner}`})`).join(', ');
      const more = entries.length > 3 ? ` and ${entries.length - 3} more` : '';
      return `Not added: the protocol-47 original${entries.length === 1 ? '' : 's'} Studio kept when it converted ${entries.length === 1 ? 'a demo' : 'demos'} in place: ${shown}${more}. The converted demo is the same recording and plays in the game.`;
    },
    // Files left out as copies of one that isn't in the queue after all: it
    // couldn't be read, or its row left while the scan ran.
    copiesGoneToast: (entries) => {
      const shown = entries.slice(0, 3).map(({ name, other }) => `${name} (looks like a copy of ${other})`).join(', ');
      const more = entries.length > 3 ? ` and ${entries.length - 3} more` : '';
      const others = new Set(entries.map(({ other }) => other)).size;
      return `Not added: ${shown}${more}. The other ${plural(others, 'file', 'files')} couldn't be read or ${plural(others, 'has', 'have')} left the queue, so add ${plural(entries.length, 'this one', 'these')} on ${plural(entries.length, 'its', 'their')} own.`;
    },
    identicalCopiesFailedToast: (count) => `Not added: ${counted(count, 'identical copy of a demo', 'identical copies of demos')} already in the queue. Studio couldn't ask about ${plural(count, 'it', 'them')}; View Logs has the reason.`,
    identicalCopiesFailedLog: (count, err) => `[copies] could not ask about ${counted(count, 'identical copy', 'identical copies')} the scan left out: ${err}`,
    IDENTICAL_COPIES_TITLE: 'Already in the queue',
    IDENTICAL_COPIES_MESSAGE: "These files are identical copies of demos already in the queue, under another name. They weren't added as new rows, which would capture every highlight twice.",
    IDENTICAL_COPIES_QUESTION: 'Point those rows at these files instead? They keep their highlights, statuses and notes.',
    IDENTICAL_COPIES_SWITCH: USE_THESE_FILES,
    IDENTICAL_COPIES_KEEP: 'Keep the queued files',
    identicalCopyQueuedMissing: (folder) => `in ${folder} (the queued file is missing)`,
    IDENTICAL_COPY_SAME_FOLDER: 'in the same folder as the queued file',
    identicalCopyOthers: (names) => ` · other copies, not added: ${names.join(', ')}`,
    PICKED_COPIES_TITLE: 'Identical copies picked',
    PICKED_COPIES_MESSAGE: "Some of the files you picked are identical copies of each other under different names. One of each was added, the one with the shortest name, so no highlight is captured twice.",
    PICKED_COPIES_OK: 'OK',
    pickedCopiesSkipped: (names) => `not added: ${names.join(', ')}`,
    identicalCopyFolder: (folder) => `in ${folder}`,
    // #21: demos whose file changed on disk after they were scanned.
    CHANGED_DEMOS_TITLE: 'Demos have changed',
    CHANGED_DEMOS_MESSAGE: "These demos' files have changed since they were scanned, so their highlights may be missing or not line up. Capture didn't start.",
    CHANGED_DEMOS_QUESTION: "Rescan them now? Their highlights are replaced by the new scan; marks, notes, status and kill ranges go with any highlight found again.",
    CHANGED_DEMOS_RESCAN: 'Rescan',
    // Opening a project with demos an older DoD Studio scanned (scan_version.js).
    OUTDATED_DEMOS_TITLE: 'Demos scanned by an older DoD Studio',
    // `n` of the project's `total` demos; "All 158" when it is every one.
    // `time`: how long it takes (rescan_estimate.js), or nothing when that
    // couldn't be worked out.
    outdatedDemosMessage: (n, total = n, time = '') => {
      const which = n < total ? `${n}/${total} demos` : (n === 1 ? '1 demo' : `All ${n} demos`);
      return `${which} in this project ${n === 1 ? 'was' : 'were'} scanned with an older DoD Studio. Rescan ${n === 1 ? 'it' : 'them'} now? Your marks, notes, status and kill ranges are carried over. `
        + (time ? `${time} ` : '')
        + `Press “Not now” to leave ${n === 1 ? 'it' : 'them'} as ${n === 1 ? 'it is' : 'they are'}; you'll be asked again the next time you open the project.`;
    },
    // How long the rescan takes (#937): `duration` is "3 s", "4 min", "an hour".
    rescanTimeLine: (duration, fullReads) => (fullReads > 0
      ? `About ${duration}: ${fullReads} need${fullReads === 1 ? 's' : ''} a full read.`
      : `About ${duration}.`),
    RESCAN_TIME_PENDING: 'Working out how long…',
    rescanEstimateFailedLog: (err) => `[rescan] could not work out how long the rescan takes: ${err}`,
    scanReadRateLog: (measured, rate) => `[scan] full reads went at ${measured} MB/s; this PC's read rate for rescan estimates is now ${rate} MB/s`,
    OUTDATED_DEMOS_RESCAN: 'Rescan',
    OUTDATED_DEMOS_NOT_NOW: 'Not now',
    // What a rescan did with the highlights' work (rescan_carry.js).
    rescanCarryToast: (kept, total) => kept === total
      ? `Rescan kept the marks, notes, status and kill ranges of ${plural(total, 'the 1 highlight with work on it', `all ${total} highlights with work on them`)}.`
      : `Rescan kept the work on ${kept} of ${counted(total, 'highlight', 'highlights')}. ${restSetAside(total - kept, 'the new scan', 'the demo')}`,
    rescanCarryLog: (kept, total, demos) => `[rescan] kept the work on ${kept} of ${counted(total, 'highlight', 'highlights')} across ${counted(demos, 'demo', 'demos')}`,
    leftOutNote,
    rescanDemoLog: (name) => `[rescan] ${name}:`,
    rescanNarrowedLog: (time, player) => `[rescan]   ${time} ${player}: the new scan splits its Kill Range over two highlights; kept on the one holding most of its kills`,
    rescanUncarriedLog: (time, player, timeline, reason, work) => `[rescan]   SET ASIDE ${time} ${player} (${timeline}): ${reason}. ${work}`,
    RESCAN_UNCARRIED_REASON: {
      'no-piece': 'the demo did not scan',
      'not-found': 'no highlight in the new scan has the same player and kills',
      'other-moment': 'the same player and kills are there only at another moment, or in another recording',
      ambiguous: 'the same player and kills fit more than one highlight',
      taken: 'another highlight\'s work went to the same highlight',
    },
    // #217: splitting a queued demo that recorded more than one map.
    queueSplitDone: (name, names) => `Split ${name} into ${names.length} demo${names.length === 1 ? '' : 's'}: ${names.join(', ')}`,
    // What happened to the original's highlight work (split_carry.js).
    // `holder` is the split demo that keeps the rest, null when there is none.
    splitCarryToast: (name, kept, total, holder = null) => kept === total
      ? `${name}: kept the marks, notes, status and kill ranges of ${plural(total, 'the 1 highlight with work on it', `all ${total} highlights with work on them`)}.`
      : `${name}: kept the work on ${kept} of ${counted(total, 'highlight', 'highlights')}. ${restSetAside(total - kept, 'the split demos', holder)}`,
    splitCarryLog: (name, kept, total, pieces) => `[split] ${name} -> ${pieces.join(', ')}: kept the work on ${kept} of ${counted(total, 'highlight', 'highlights')}`,
    splitNarrowedLog: (time, player, piece) => `[split]   ${time} ${player}: its Kill Range spans two highlights in ${piece}; kept on the one holding most of its kills`,
    splitUncarriedLog: (time, player, timeline, reason, work, aside) => `[split]   ${aside ? 'SET ASIDE' : 'NOT KEPT'} ${time} ${player} (${timeline}): ${reason}. ${work}`,
    SPLIT_UNCARRIED_REASON: {
      'no-piece': 'its map was not written as a demo of its own (shorter than a minute)',
      'not-found': 'no highlight in the split demo has the same player and kills',
      'other-moment': 'the same player and kills are there only at another moment, or in another recording',
      ambiguous: 'the same player and kills fit more than one highlight',
      taken: 'another highlight\'s work went to the same highlight',
    },
    splitWorkText: ({ curation, status, picked, notes, clipName, range }) => [
      curation && `Review: ${curation}`,
      status && `Status: ${status}`,
      picked && 'Picked',
      range && `Kill Range: ${range}`,
      clipName && `Clip name: "${clipName}"`,
      notes && `Note: "${notes}"`,
    ].filter(Boolean).join('; '),
    queueSplitFailed: (name, err) => `Could not split ${name}: ${err}`,
    // A Split refused while a repair of the same demo runs (queue_split.js).
    queueSplitBusyRepair: (name) => `${name} isn't split: a repair of it is running. Try again once it ends.`,
    // The queue's line while a split runs (#951).
    queueSplitHead: (name) => `Splitting ${name}`,
    QUEUE_SPLIT_ADDING: 'adding its maps to the queue',
    queueSplitDoneLine: (elapsed, leftOut = 0, already = 0) => `Done in ${elapsed}: split 1 demo${already ? `; ${counted(already, 'map', 'maps')} already split` : ''}${leftOut ? `; ${counted(leftOut, 'map', 'maps')} under a minute left out` : ''}`,
    // The scan of the maps was cancelled or failed: the demo's row stays
    // (queue_swap.js, #1735).
    queueSplitKept: (name) => `${name} stays in the queue: its maps were saved next to it, but their scan did not finish. Press Add its maps on its row to add them.`,
    queueSplitKeptLog: (name, elapsed) => `[split] queue: ${name} kept in the queue after ${elapsed}, its maps not put in its place`,
    // Add its maps: a row whose maps are already split next to it puts
    // those files in its place, without splitting again (queue_split.js).
    queueAddPiecesHead: (name) => `Adding the maps of ${name}`,
    queueAddPiecesDoneLine: (elapsed) => `Done in ${elapsed}: added the maps of 1 demo`,
    queueAddPiecesStartLog: (name, count) => `[split] queue: adding the ${count} map${count === 1 ? '' : 's'} already split next to ${name}`,
    queueAddPiecesEndLog: (name, elapsed) => `[split] queue: ${name} swapped for its maps in ${elapsed}`,
    // Add its maps refused while a repair of the same demo runs (queue_split.js).
    queueAddPiecesBusyLog: (name) => `[split] queue: Add its maps for ${name} not started: a repair of it is running. Try again once it ends.`,
    // queue_swap.js: the new demos' scan ended, but not every file is in the
    // queue (deleted since, there but not added, as one the scan couldn't
    // read, `unread`, or left out as `copies`, `[{ file, row, why }]`,
    // identical copies of a row that can't stand for them), so the original
    // stays; or queued identical copies took the place of their files (#2444);
    // or the original's row had already left the queue, so nothing is carried.
    // `button`: the one on the row that finishes it while every file is there and whole.
    queueSwapMissingLog: (name, files) => `[queue] ${name} kept in the queue: ${files.join(', ')} ${files.length === 1 ? 'is' : 'are'} not in the queue after the scan (deleted or moved?); the demos it added were taken back out`,
    queueSwapUnreadLog: (name, files) => `[queue] ${name} kept in the queue: ${files.join(', ')} ${files.length === 1 ? 'was' : 'were'} not added by the scan (could not be read?); the demos it added were taken back out`,
    queueSwapCopyLog: (name, copies) => `[queue] ${name} kept in the queue: left out of the scan as identical copies: ${copies.map(identicalCopyText).join(', ')}; the demos it added were taken back out`,
    queueSwapStandInLog: (name, copies) => `[queue] ${name}: ${copies.map(({ file, row }) => `${row}, in the queue already, is identical to ${file} and stands for it`).join('; ')}`,
    queueKeptMissing: (name, button, files, copies = [], unread = []) => {
      const why = [
        files.length > 0 && `${files.join(', ')} ${files.length === 1 ? 'is' : 'are'} no longer next to it`,
        unread.length > 0 && `${unread.join(', ')} couldn't be added to the queue`,
        ...copies.map(identicalCopyText),
      ].filter(Boolean);
      const next = files.length + unread.length === 0 && copies.every((c) => c.why !== 'original')
        ? ` To finish, press ${button} on its row${copies.some((c) => c.why === 'file-missing') ? ` and choose ${USE_THESE_FILES}` : ''}.` : '';
      return `${name} stays in the queue: ${why.join(', and ')}, so nothing was put in its place.${next}`;
    },
    queueSwapRowGoneLog: (name) => `[queue] ${name} had left the queue before its new demos were in; nothing was carried to them`,
    // #217: the activity log's lines when picks are in demos with several
    // maps: one per demo naming what is captured and what is left out, or
    // one count when there are more than queue_split.js's FIRST_MAP_LINES_MAX.
    captureFirstMapOnlyDemo: (name, maps) => {
      const rest = maps.slice(1);
      if (rest.every((map) => map === maps[0])) {
        return `[capture] ${name} recorded ${maps[0]} ${maps.length} times: capturing the first only (split the demo to capture the rest)`;
      }
      return `[capture] ${name} recorded ${maps.length} maps: capturing ${maps[0]} only; `
        + `${rest.join(', ')} ${rest.length === 1 ? 'is' : 'are'} left out (split the demo to capture ${rest.length === 1 ? 'it' : 'them'})`;
    },
    captureFirstMapOnly: (n) => `[capture] Capturing only the first map of ${counted(n, 'demo', 'demos')} that recorded more than one map; `
      + `split ${plural(n, 'it', 'them')} to capture the maps after it`,
    RELOCATE_CANCEL_PLAIN: 'Cancel',
    LOAD_PROJECT_ERROR: 'Error loading project session.',
    SCAN_HOLDS_PROJECT: 'Demos are being scanned: this project stays open until they are in it. Cancel Scan stops the scan.',

    // The queue's progress line through a scan (#951): queue_progress.js.
    SCAN_STARTING: 'Looking for demos…',
    // A split's scan waiting its turn behind another scan (#1734).
    SCAN_WAITING: 'Waiting for the scan before it to finish…',
    // Opening a project, on the queue's line (#958).
    OPENING_PROJECT: 'Opening the project…',
    CHECKING_PROJECT_DEMOS: "Checking the project's demos are where they were…",
    // The line once it has opened, so the last scan's "Done in…" doesn't come back.
    projectOpenedLine: (n) => `Opened the project: ${n} demo${n === 1 ? '' : 's'}`,
    lookingForMissingDemos: (n) => `Looking for ${n} missing demo${n === 1 ? '' : 's'}…`,
    lookingLine: (folders, demos, last) => {
      const n = (x) => withCommas(x || 0);
      const was = last > 0 ? ` (about ${n(last)} last time)` : '';
      return `Looking for demos: ${n(folders)} folder${folders === 1 ? '' : 's'}${was}, ${n(demos)} demo${demos === 1 ? '' : 's'} found`;
    },
    // Then 64 KB of each, to skip demos already queued and identical copies; all of
    // `whole`, one that looks like another (#1584).
    keyingLine: (done, total, whole = null) => {
      const n = (x) => withCommas(x || 0);
      return `Checking which demos are new: ${n(done)} of ${n(total)}${whole ? `, reading all of ${whole} to tell it from a copy` : ''}`;
    },
    scanDoneLine: (elapsed, { added = 0, rescanned = 0, unchanged = 0, leftOut = 0, replaced = 0 } = {}) => {
      const parts = [
        added > 0 && `${added} demo${added === 1 ? '' : 's'} added${replaced > 0 ? ` (${replaced} in the project replaced)` : ''}`,
        leftOut > 0 && `${leftOut} cop${leftOut === 1 ? 'y' : 'ies'} not added`,
        rescanned > 0 && `${rescanned} rescanned`,
        unchanged > 0 && `${unchanged} already in the queue`,
      ].filter(Boolean);
      return `Done in ${elapsed}: ${parts.length ? parts.join(', ') : 'no demos found'}`;
    },
    scanCancelledLine: (elapsed, added) => `Cancelled after ${elapsed}: ${added > 0 ? `${added} demo${added === 1 ? '' : 's'} added` : 'nothing added'}`,
    // Appended to the two lines above when the scan skipped demos (#23).
    skippedStatusSuffix: (n) => (n > 0 ? `, ${n} could not be read` : ''),
    // `skipped` is [{name, reason}]; names the first three, counts the rest.
    skippedDemosToast: (skipped) => {
      const shown = skipped.slice(0, 3).map((s) => `${s.name} (${s.reason})`).join('; ');
      const more = skipped.length > 3 ? `; and ${skipped.length - 3} more` : '';
      return `${counted(skipped.length, 'demo', 'demos')} could not be read and ${plural(skipped.length, 'was', 'were')} skipped: ${shown}${more}`;
    },
    statusGeneric: (status) => `Status: ${status}`,
    SCAN_CANCELLING_STATUS: 'Cancelling…',
    SCANNING_PLEASE_WAIT_ROW: 'Scanning... please wait.',
    scanCompleteToast: (count, unchanged = 0) =>
      unchanged > 0
        ? `Scan complete (${count} new or changed ${plural(count, 'demo', 'demos')} found, ${unchanged} already in the queue and unchanged)`
        : `Scan complete (${counted(count, 'demo', 'demos')} found)`,
    // #531: the folder walk's bounds stopped it short; `cap` is the scan's.
    scanCapToast: (cap) => {
      const parts = [];
      if (cap.depth) parts.push(`folders more than ${cap.max_depth} levels down were not read`);
      if (cap.entries) parts.push(`the walk stopped after ${withCommas(cap.max_entries)} files and folders`);
      return `Some demos may be missing: ${parts.join(', and ')}. Add a folder further down to scan the rest.`;
    },
    scanCancelledToast: (count) =>
      count > 0
        ? `Scan cancelled (${counted(count, 'demo', 'demos')} added before cancel)`
        : 'Scan cancelled, nothing added',
    scanErrorToast: (err) => `Error: ${err}`,
    scanErrorStatus: (err) => `Could not scan: ${err}`,
    scanRedrawFailedLog: (err) => `Could not redraw the queue after a failed scan: ${err}`,

    EXPORT_POOL_FREE_DEFAULT: 'Capture Output Free: 0.0 GB',
    exportPoolFree: (gb) => `Capture Output Free: ${gb} GB`,
    EXPORT_POOL_ERROR: 'Capture Output Free: Error calculating space',

    QUEUE_ALREADY_EMPTY: 'Queue is already empty.',
    NO_DEMOS_MATCH_SEARCH: 'No demos match the current search.',
    filterScopeNote: (visible, total) => ` (search filter active — only considered ${visible} of ${counted(total, 'demo', 'demos')} in the queue)`,
    NOTHING_TRACKED_TO_CLEAR: 'Nothing to clear — every visible demo has tracked work on it.',
    removedUntrackedToast: (count, keptNote, scopeNote) => `Removed ${count} untracked ${plural(count, 'demo', 'demos')}${keptNote}.${scopeNote}`,
    keptWithTrackedWork: (count) => `, kept ${count} with tracked work`,
    clearUntrackedLog: (count, keptNote, scopeNote, names) => `[queue] Clear Untracked: removed ${counted(count, 'demo', 'demos')}${keptNote}.${scopeNote} — ${names}`,

    CLEAR_SELECTED_TITLE: 'Clear Selected Demos',
    CLEAR_ALL_TITLE: 'Clear All Demos',
    REMOVE_TRACKED_DEMO_TITLE: 'Remove Tracked Demo',
    CLEAR_SELECTED_ANYWAY: 'Clear Selected Anyway',
    CLEAR_ALL_ANYWAY: 'Clear All Anyway',
    REMOVE_ANYWAY: 'Remove Anyway',
    CLEAR_ANYWAY_DEFAULT: 'Clear Anyway',
    VERB_REMOVES: 'removes',
    clearSummaryTracked: (verb, count, trackedCount) => `This ${verb} ${counted(count, 'demo', 'demos')} — ${plural(count, 'it has', `${trackedCount} of them ${plural(trackedCount, 'has', 'have')}`)} tracked work (a Pending/Captured/Rendered status, a note, or an edited kill range) that will be lost. This cannot be undone.`,
    clearSummaryUntracked: (verb, count) => `This ${verb} ${counted(count, 'demo', 'demos')}. ${plural(count, 'It has no tracked work on it.', 'None currently have tracked work on them.')} This cannot be undone.`,

    NO_DEMOS_SELECTED: 'No demos selected — check rows in the queue first.',
    allSelectedHiddenToast: (count) => `${plural(count, 'The selected demo is', `All ${count} selected demos are`)} hidden by the current search — nothing visible to remove.`,
    hiddenCheckedNote: (count) => ` (${count} other selected ${plural(count, 'demo', 'demos')} hidden by the search filter ${plural(count, 'was', 'were')} left untouched)`,
    removeSelectedConfirm: (count, hiddenNote) => `Remove ${count} selected ${plural(count, 'demo', 'demos')} from the queue?${hiddenNote}`,
    removedSelectedToast: (savedFirst, count, hiddenNote) => `${savedFirst ? 'Saved, then removed' : 'Removed'} ${counted(count, 'demo', 'demos')} from the queue.${hiddenNote}`,
    clearSelectedLog: (count, savedNote, hiddenNote, names) => `[queue] Clear Selected: removed ${counted(count, 'demo', 'demos')}${savedNote}.${hiddenNote} — ${names}`,
    removeAllConfirm: (count, note) => `Remove ${counted(count, 'demo', 'demos')} from the queue? ${plural(count, "It has no tracked work on it.", "None have tracked work on them.")}${note}`,
    clearedAllToast: (savedFirst, count, note) => `${savedFirst ? 'Saved, then cleared' : 'Cleared'} ${counted(count, 'demo', 'demos')} from the queue.${note}`,
    clearAllLog: (count, savedNote, note, names) => `[queue] Clear All: removed ${counted(count, 'demo', 'demos')}${savedNote}.${note} — ${names}`,
    SAVED_SESSION_FIRST_NOTE: ' (saved session first)',
  },
  // ── rescan_recent.js: every recent session's outdated demos in one go (#938)
  RESCAN_RECENT: {
    TITLE: 'Rescan recent sessions',
    MESSAGE: 'These sessions have demos an older DoD Studio scanned. Rescan them all now? Each session is backed up first (a .before-rescan copy beside it), then rescanned and saved. Marks, notes, status and kill ranges are carried over.',
    SKIP_HINT: 'This takes a while: “Skip for now” leaves a session until you next open it.',
    RESCAN_ALL: 'Rescan all',
    CANCEL: 'Cancel',
    NOT_NOW: 'Not now',
    SKIP: 'Skip for now',
    SKIPPED: 'Skipped',
    TIME_PENDING: 'working out how long…',
    ALL_CURRENT_TOAST: 'Every recent session is up to date.',
    NONE_RECENT_TOAST: 'No recent sessions to rescan.',
    BUSY_TOAST: 'Recent sessions are already being rescanned.',
    READING: 'Reading recent sessions…',
    demos: (n) => `${n} demo${n === 1 ? '' : 's'}`,
    MISSING: 'file not found, skipped',
    UNREADABLE: "couldn't be read, skipped",
    total: (duration) => `Total: about ${duration}.`,
    // The progress line: which session, which step.
    step: (i, n, name, what) => `${name} (${i} of ${n}): ${what}`,
    STEP_BACKUP: 'backing up…',
    STEP_OPEN: 'opening…',
    stepScan: (n) => `rescanning ${n} demo${n === 1 ? '' : 's'}…`,
    STEP_SAVE: 'saving…',
    STEP_REOPEN: 'Reopening the session you had open…',
    STOPPING: 'stopping after this session…',
    doneToast: (done, total, failed) => `Rescanned ${done} of ${total} session${total === 1 ? '' : 's'}`
      + (failed > 0 ? `; ${failed} failed (see View Logs).` : '.'),
    // Activity log, one line per session, like #926's [scan] lines.
    doneLog: (name, demos, elapsed, backup) => `[rescan] ${name}: ${counted(demos, 'demo', 'demos')} rescanned in ${elapsed} and saved (backup: ${backup})`,
    failedLog: (name, elapsed, err) => `[rescan] ${name}: failed after ${elapsed}, not saved: ${err}`,
    skippedLog: (name) => `[rescan] ${name}: skipped for now`,
    missingLog: (path) => `[rescan] ${path}: file not found, skipped`,
    noDemosLog: (name) => `[rescan] ${name}: none of its outdated demos are on disk, nothing to rescan`,
    stoppedLog: (left) => `[rescan] stopped by Cancel; ${counted(left, 'session', 'sessions')} left as ${plural(left, 'it was', 'they were')}`,
    OPEN_FAILED: "the session didn't open",
    SCAN_FAILED: 'the scan failed',
    SAVE_FAILED: "the session wasn't saved",
    SESSION_CHANGED: 'another session was opened while it scanned',
    SCAN_RUNNING_TOAST: 'A scan is running: rescan recent sessions once it ends.',
  },
  // ── demo_groups.js: one half split where the recorder crashed and
  //    reconnected, kept together as a demo group (#1646)
  DEMO_GROUPS: {
    GROUP: 'Group',
    NOT_NOW_TITLE: 'Not now: asked again when the project is opened again.',
    NEVER: 'Never for these',
    // Ungroup on the group's queue row (#2065).
    UNGROUP_BUTTON: 'Ungroup',
    UNGROUP_TITLE: 'Split this half back into separate demos. It is not offered again. Right-click a demo to group it later.',
    groupedToast: (count) => `Grouped ${count} demos as one half. Right-click one to ungroup.`,
    ungroupedToast: (count) => `Ungrouped ${count} demos.`,
    badge: (part, count) => `Part ${part}/${count}`,
    badgeTitle: (names) => `One half split by reconnects, kept as a group:\n${names.join('\n')}`,
    // A group shown as one demo (#1646 part 2): the queue row, its toggle,
    // and the part each highlight comes from in Highlight Details.
    groupName: (firstName, count) => `${firstName} + ${count - 1} more (one half in ${count} parts)`,
    SHOW_PARTS: 'Show the parts',
    HIDE_PARTS: 'Hide the parts',
    partChip: (part, count) => `part ${part}/${count}`,
    partChipTitle: (name) => `From ${name}: captured from this file`,
    attention: (n) => `${n} part${n === 1 ? '' : 's'} to check`,
    ATTENTION_TITLE: 'A part shows a warning on its own row (missing, damaged, or another problem): open the group to see it.',
    partsNotQueued: (n) => `· ${n} part${n === 1 ? '' : 's'} not in the queue`,
    CHECK_TITLE: 'Tick every part of this half (for Clear Selected)',
    // Launch Preview on a group plays one part (#1646).
    previewPartToast: (name) => `Previewing ${name}, one part of the group.`,
    previewPartLog: (name, count) => `[demo groups] Launch Preview plays one part of a ${count}-part group: ${name}`,
    // Right-click menu items on a queue row, and on a group's row.
    MENU_UNGROUP: 'Ungroup this half',
    MENU_GROUP: 'Group the parts of this half',
    MENU_REMOVE_GROUP: 'Remove all parts from Queue',
    groupMenuLabel: (name) => `Actions for ${name}`,
    removeGroupRefused: (why) => `The group was not removed. ${why}`,
    removeGroupConfirm: (count) => `Remove all ${count} parts from the queue? Some have work on them (marks, notes, captures). The files stay on disk.`,
    // Activity log (#873).
    offerLog: (names, confidence, reason) => `[demo groups] offered (${confidence}): ${names.join(', ')} (${reason})`,
    goneLog: (names) => `[demo groups] not saved: a part left the queue while asked about ${names.join(', ')}`,
    NOT_NOW_LOG: 'not now',
    decidedLog: (decision, names) => `[demo groups] ${decision}: ${names.join(', ')}`,
    partReplacedLog: (decision, gone, replacement) => `[demo groups] ${decision}: ${replacement} takes the place of ${gone}`,
  },
};
