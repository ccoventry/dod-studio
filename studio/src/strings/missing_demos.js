// Demos missing from disk (#1964): the Master Demo Queue's line, Look again,
// and the list of moved demos to tick.

const demos = (n) => `${n} demo${n === 1 ? '' : 's'}`;
const is = (n) => (n === 1 ? 'is' : 'are');
const FEW = 3;
const fewNames = (names) => (names.length > 0 && names.length <= FEW ? ` (${names.join(', ')})` : '');

// A cloud file whose data isn't on this PC is never read by a search.
const ONLINE_ONLY_NOTE = "A file that may be it is online only, and checking it would download it. Make it available offline, then Look again, or use Locate… to pick it.";

export const MISSING_DEMOS_STRINGS = {
  MISSING_DEMOS: {
    line: (n) => `${demos(n)} ${is(n)} missing`,
    LOOK_AGAIN: 'Look again',
    LOOKING: 'Looking…',
    LOOK_ALL_TITLE: 'Checks where each missing demo was, then looks for ones that moved. Use it once a cloud or USB drive is ready.',
    LOOK_ONE_TITLE: 'Checks where this demo was, then looks for it in case it moved.',
    // The line and the queue's progress line while a look runs, step by step.
    checking: (n) => (n === 1 ? 'Checking where the missing demo was…' : `Checking where the ${n} missing demos were…`),
    searching: (n) => `Searching the project's folders for ${demos(n)}…`,
    searchingNear: (n) => `Looking for ${n} other missing demo${n === 1 ? '' : 's'} near the one you located…`,
    CHECKING_PICKED: 'Checking the file you picked…',
    checkingFound: (n) => `Checking ${n} found file${n === 1 ? '' : 's'}…`,

    ONLINE_ONLY_NOTE,
    // What a look found. `name` is set when it was one row's own Look again.
    result: ({ back = 0, moved = 0, missing = 0, name = null }) => {
      if (name) {
        if (back > 0) return `${name} is back.`;
        return moved > 0 ? `${name} was found in its new place.` : `${name} is still missing.`;
      }
      const parts = [];
      if (back > 0) parts.push(`${demos(back)} ${is(back)} back`);
      if (moved > 0) parts.push(`${parts.length ? moved : demos(moved)} found in a new place`);
      if (parts.length === 0) return `${demos(missing)} ${is(missing)} still missing.`;
      if (missing > 0) parts.push(`${missing} still missing`);
      return `${parts.join(', ')}.`;
    },
    foundNote: (n) => `${n === 1 ? 'A copy was' : `Copies of ${n} were`} found: use the Use found copy button on ${n === 1 ? 'its row' : 'their rows'}.`,
    HELD_NOTE: 'A capture batch is running, so nothing was changed.',
    LOOK_FAILED: "Couldn't look for the missing demos. Try again.",
    STILL_OPENING: 'The project is still opening. Look again once it has.',
    pickUnreadable: (name) => `${name} couldn't be read, so the row was left as it is. Check that its drive is ready, then try again.`,
    FOUND_CHECK_FAILED: "Couldn't check the files that were found, so nothing was changed. Try again.",
    othersOnlineOnly: (n) => `${demos(n)} may be in that folder too, but the files are online only. Make them available offline, then Look again.`,
    OTHERS_STOPPED: 'The search near that demo stopped early, so more missing demos may be there. Use Locate… on another one.',

    // The list of moved demos, a tick on each.
    OTHERS_TITLE: 'Found the others too',
    othersMessage: (n, name) => `${n === 1 ? 'Another missing demo was' : `${n} other missing demos were`} found near ${name}. Each is the same file that was scanned. Untick any you don't want.`,
    OTHERS_CANCEL: 'Only this one',
    MOVED_TITLE: 'Demos have moved',
    movedMessage: (n) => `${n === 1 ? 'A missing demo was' : `${n} missing demos were`} found somewhere else. Each is the same file that was scanned. Untick any you don't want.`,
    MOVED_CANCEL: 'Leave as missing',
    ALL: 'All',
    useLabel: (ticked, total) => {
      if (ticked < total) return ticked === 0 ? 'Use ticked' : `Use ${ticked} of ${total}`;
      return total === 1 ? 'Use it' : `Use all ${total}`;
    },

    // The activity log.
    lookStartLog: (n) => `[project] Look again: ${n} missing demo(s)`,
    lookEndLog: ({ back, moved, missing, ms }) => `[project] Look again: ${back} back, ${moved} at a new place, ${missing} still missing, in ${ms} ms`,
    LOOK_REPLACED_LOG: '[project] Look again: its demos left the queue meanwhile (another project, or cleared); nothing changed',
    LOOK_FAILED_LOG: '[project] Look again: the files could not be checked',
    foundLog: (found, names) => `[project] found ${found} moved demo(s)${fewNames(names)}, asking`,
    answerLog: (used, offered) => `[project] using ${used} of ${offered} found demo(s)`,
    othersLog: ({ located, others, found, ms }) => `[project] located ${located}; looked near it for ${others} other missing demo(s): ${found} found, in ${ms} ms`,
    othersSkippedLog: (others, why) => `[project] didn't look for the ${others} other missing demo(s): ${why}`,
    OTHERS_SKIPPED_LOOKING: 'a look is already running',
    OTHERS_SKIPPED_BATCH: 'a capture batch is running',
    OTHERS_SKIPPED_OPENING: 'a project is opening',
    relocatedLog: (used, gone, ms) => `[project] pointed ${used} demo(s) at the files found, ${gone} no longer usable, in ${ms} ms`,
    locateLog: (name, outcome) => `[project] Locate ${name}: ${outcome}`,
    SEARCH_FAILED_LOG: '[project] the search for moved demos failed; no row was changed',
  },
};
