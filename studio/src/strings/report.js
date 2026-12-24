// strings/report.js: the app's text for Help > Report a problem / Suggest
// something (#934). Part of the STRINGS catalog that ../strings.js
// assembles (#604).

import { plural } from '../plural.js';

export const REPORT_STRINGS = {
  REPORT: {
    MENU_ITEM: 'Report a problem / Suggest something…',
    MENU_ITEM_TITLE: 'Write what happened or what you would like, and save it with the logs you choose, to post on GitHub or send to someone',
    TITLE: 'Report a problem or suggest something',
    KIND_LABEL: 'This is',
    KIND_PROBLEM: 'A problem',
    KIND_SUGGESTION: 'A suggestion',
    WHERE_LABEL: 'Where did it happen?',
    WHERE_STUDIO: 'In Studio (a page, a button, a scan)',
    WHERE_GAME: 'In the game (a demo, the HUD, a crash)',
    WHERE_CAPTURE: 'A capture or a render',
    DESCRIPTION_LABEL: 'What happened, or what would you like?',
    DESCRIPTION_PLACEHOLDER_PROBLEM: 'What you did, what you expected, and what happened instead. The demo and the time in it help a lot.',
    DESCRIPTION_PLACEHOLDER_SUGGESTION: 'What you would like Studio to do, and what it would help you make.',
    FILES_LABEL: 'Attach',
    FILES_NONE: 'No logs from today or yesterday were found.',
    FILES_READING: 'Looking for the logs…',
    // One line per kind of file, under its name.
    KIND_ACTIVITY_LOG: "Studio's activity log: what Studio did, step by step",
    KIND_HOOK_LOG: "The game's DoD Studio log: what happened inside the game",
    KIND_CRASH_DUMP: "Crash dump: a copy of the program's memory when it crashed or froze. Large, and it can hold anything that was in memory, so only send it when asked",
    fileSizeCut: (size, kept) => `${size}; only its last ${kept} goes in`,
    // A crash dump's size and when it was written: the newest can be weeks old.
    fileSizeDated: (size, date) => `${size}, from ${date}`,
    SHOW_FILE: 'Show',
    SHOW_FILE_TITLE: 'Show this file in Explorer',
    VERSIONS_LABEL: 'Always included',
    VERSIONS_READING: 'Reading the versions…',
    PRIVACY: 'Your Windows user name is taken out of the paths in every log before it is saved. In the logs, your PC name and the Steam sign-ins this PC remembers are masked where they name the PC or the account: as a network PC or a whole folder in a path, as the PC in PC\\user, after an @, and after a user, account, login, computer or host label, with or without the word name after it (User name:, Host Name:). Anywhere else a log keeps them, so a demo, map or player name elsewhere in a line keeps its name, and the logs still name the demos, maps and players you worked with. A password setting\'s value is blanked in the logs: a setting whose name holds password or passwd, or pw, pwd, pass, key or token joined to another word by _ (like _pw or cl_pass2), and key, pass, pw, pwd or token on its own, or a name holding rcon or secret, when quoted or right before =. A crash dump has your user name masked in its paths, and your PC name and the Steam sign-ins masked as words, but it can still hold anything else that was in memory. Some can stay in a log or a dump: a PC name under 6 letters outside a network path, a Steam sign-in under 6 letters outside Steam\'s own setting, a name run together with other letters or digits, a PC name or sign-in right before .dll or .exe, and in a log a PC name or sign-in as the last folder of a path without quotes, right before a space. Nothing is sent: you save one file and choose where it goes.',
    SAVE_BUTTON: 'Save report…',
    // Shown only while the form is what the saved zip holds, so nothing
    // unsaved is cleared (#1621).
    NEW_BUTTON: 'Start a new report',
    NEW_TITLE: 'Clears the text and the saved report, and ticks the logs again, for another report',
    SAVE_TITLE_NEEDS_TEXT: 'Write what happened first',
    CLOSE_BUTTON: 'Close',
    SAVE_DIALOG_TITLE: 'Save the report',
    ZIP_FILTER: 'Zip file',
    // Shown in the progress line while the zip is written.
    STATUS_STARTING: 'Saving the report…',
    statusAdding: (file, pct) => `Adding ${file}… ${pct}%`,
    saved: (name, size) => `Saved ${name} (${size}). Now send it one of these ways:`,
    // `limit` is GitHub's attachment limit (report_logic.js).
    tooBigForGitHub: (limit) => `This file is over ${limit}, which GitHub will not take. Untick the crash dump and save again, or send it another way.`,
    // Ticked files gone between reading the list and saving (a new day, a newer dump).
    filesGone: (names) => `Left out, gone since the list was read: ${names}. The report says so.`,
    saveFailed: (err) => `The report could not be saved: ${err}`,
    GITHUB_BUTTON: 'Open a GitHub issue',
    GITHUB_TITLE: "Opens GitHub's new-issue page with your text filled in (needs a GitHub account)",
    GITHUB_NEXT: 'Drag the saved .zip into the issue on GitHub, then press Submit.',
    GITHUB_PUBLIC: 'Anyone can download a file attached to a GitHub issue. If a crash dump is ticked, send the report the other way.',
    githubOpenFailed: (err, otherWay) => `The GitHub page could not be opened: ${err}. Use "${otherWay}" instead.`,
    OTHER_WAY_BUTTON: 'Show the file and copy the text',
    OTHER_WAY_TITLE: 'No GitHub account? Shows the .zip in Explorer and copies the report text',
    // The one place another contact (a Discord server) goes when there is one.
    OTHER_WAY_NEXT: 'The report text is copied. Send this file and the copied text to whoever asked for it.',
    copyFailed: (name) => `The text could not be copied; it is also inside the .zip as ${name}.`,
    // report.txt and the GitHub issue body.
    TEXT_KIND_PROBLEM: 'Problem',
    TEXT_KIND_SUGGESTION: 'Suggestion',
    textKind: (kind) => `Kind: ${kind}`,
    textWhere: (where) => `Where: ${where}`,
    TEXT_WHERE_STUDIO: 'In Studio',
    TEXT_WHERE_GAME: 'In the game',
    TEXT_WHERE_CAPTURE: 'A capture or render',
    TEXT_VERSIONS: 'Versions',
    textStudio: (version, channel) => `DoD Studio: ${version} (${channel} channel)`,
    textEngine: (engine) => `Game engine: ${engine}`,
    textHlae: (hlae) => `HLAE: ${hlae}`,
    textWindows: (windows) => `Windows: ${windows}`,
    TEXT_FILES: 'Attached files',
    TEXT_NO_FILES: 'No files attached.',
    TEXT_MISSING: 'Ticked but gone when the report was saved (not attached)',
    textMissing: (name) => `- ${name}`,
    textFile: (name, size) => `- ${name} (${size})`,
    textFileCut: (name, kept) => `- ${name} (its last ${kept})`,
    TEXT_ZIP_HINT: '(The logs are in the .zip attached below.)',
    textCut: (name) => `(Cut to fit a web address: the whole text is ${name} in the .zip.)`,
    UNKNOWN_VERSION: 'unknown',
    // The crash prompt (crash_notice.js): a toast at start or when Studio
    // comes back to the front after the game or Studio closed unexpectedly.
    crashToast: (what, time, more) => `${what} closed unexpectedly at ${time}.${more ? ` ${more}` : ''} Report it?`,
    CRASH_WHAT_GAME: 'The game',
    CRASH_WHAT_STUDIO: 'DoD Studio',
    crashMore: (count) => `${count} more waiting.`,
    CRASH_REVIEW: 'Review',
    CRASH_NOT_NOW: 'Not now',
    CRASH_NEVER: "Don't ask again",
    // The description a crash's report starts with; the user adds what they
    // were doing.
    crashDescription: (what, time, detail) => `${what} closed unexpectedly at ${time}${detail ? ` (${detail})` : ''}.\n\nWhat I was doing: `,
    CRASH_PROMPT_LABEL: 'After a crash',
    CRASH_PROMPT_ASK: 'Ask me to report it',
    CRASH_PROMPT_OFF: "Don't ask",
    crashPromptFailed: (err) => `The crash setting could not be saved: ${err}`,
    // Log lines (#873).
    openedLog: 'Report a problem: opened',
    newReportLog: 'Report a problem: started a new report',
    githubLog: 'Report a problem: opened the GitHub issue page',
    otherWayLog: 'Report a problem: showed the file and copied the text',
    githubFailedLog: (err) => `Report a problem: the GitHub issue page could not be opened: ${err}`,
    filesGoneLog: (count) => `Report a problem: ${count} ticked ${plural(count, 'file was', 'files were')} gone when saving; the report says so`,
    crashReviewLog: (id) => `Report a problem: opened for crash ${id}`,
    crashNotNowLog: (id) => `Report a problem: crash ${id} set aside for now`,
  },
};
