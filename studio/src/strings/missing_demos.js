// Demos missing from disk (#1964): the Master Demo Queue's line, Look again,
// and the list of moved demos to tick.

import { counted, plural } from '../plural.js';

const demos = (n) => counted(n, 'demo', 'demos');
const is = (n) => plural(n, 'is', 'are');
const FEW = 3;
const fewNames = (names) => (names.length > 0 && names.length <= FEW ? ` (${names.join(', ')})` : '');

// A search never reads a file in the cloud. OneDrive and Dropbox mark which
// files are on this PC, so making one available offline helps there; Google
// Drive's streaming drive doesn't, so there only Locate… does.
const inCloud = (n) => (n === 1
  ? 'in the cloud, and checking it could download all of it. Use Locate… to pick it, or on OneDrive or Dropbox make it available offline, then Look again.'
  : 'in the cloud, and checking them could download all of them. Use Locate… to pick them, or on OneDrive or Dropbox make them available offline, then Look again.');
const SAME_START = 'the same size and the same start as the file that was scanned';
const foundAs = (n) => (n === 1 ? `It has ${SAME_START}.` : `Each has ${SAME_START}. Untick any you don't want.`);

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
    // Counts the demos looked for where they would be had they moved along with
    // the one located by hand.
    samePlace: (done, total) => `Looking beside the demo you located… ${done} of ${total}`,
    searchingNear: (n) => `Looking for ${n} other missing demo${n === 1 ? '' : 's'} near the one you located…`,
    CHECKING_PICKED: 'Checking the file you picked…',
    checkingFound: (n) => `Checking ${n} found file${n === 1 ? '' : 's'}…`,

    // How many of the demos still missing may be files in the cloud.
    onlineOnlyNote: (n) => `${n === 1 ? 'A file that may be a missing demo is' : `Files that may be ${n} of the missing demos are`} ${inCloud(n)}`,
    // How many of the demos still missing have a file with their size and start
    // that ends differently, which is never offered (#1972).
    damagedFoundNote: (n) => plural(
      n,
      "The file found for a missing demo starts like it but ends differently, so one of the two is damaged and it isn't offered. Use Locate… to pick it anyway.",
      `The files found for ${n} missing demos start like them but end differently, so one of each two is damaged and they aren't offered. Use Locate… to pick one anyway.`,
    ),
    // How many the search that stopped early didn't find.
    searchStoppedNote: (n) => `The search stopped early, so ${n === 1 ? 'a copy' : 'copies'} may be in folders it did not reach. Use Locate… to pick the file${n === 1 ? '' : 's'}.`,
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
    HELD_NOTE: "A capture batch is running, so what was found elsewhere wasn't offered.",
    LOOK_FAILED: "Couldn't look for the missing demos. Try again.",
    STILL_OPENING: 'The project is still opening. Look again once it has.',
    pickUnreadable: (name) => `${name} couldn't be read, so the row was left as it is. Check that its drive is ready, then try again.`,
    // Start Capture Batch, when the check itself failed.
    PICKED_CHECK_FAILED: "Couldn't check that the picked demos are still there, so the batch wasn't started. Try again.",
    // A preview, a review or another action waiting for a slow drive.
    CHECKING_FILE: "Checking that the demo's file is there…",
    LOOK_BLOCKED: 'DoD Studio is already looking for missing demos',
    FOUND_CHECK_FAILED: "Couldn't check the files that were found, so nothing was changed. Try again.",
    othersOnlineOnly: (n) => `${n === 1 ? 'Another missing demo' : `${n} other missing demos`} may have moved along with it, but the file${n === 1 ? ' is' : 's are'} ${inCloud(n)}`,
    // The same once it was said of each of them.
    othersStillOnlineOnly: (n) => `${n} more may have moved along with it, in the cloud.`,
    // Locate… worked, and the others weren't looked for.
    othersSkipped: (n, why) => `The other ${n === 1 ? 'missing demo wasn\'t' : `${n} missing demos weren't`} looked for, because ${why}. Use Look again once that's over.`,
    OTHERS_STOPPED: 'The search near that demo stopped early, so more missing demos may be there. Use Locate… on another one.',

    // The list of moved demos, a tick on each.
    OTHERS_TITLE: 'Found the others too',
    othersMessage: (n, name) => `${n === 1 ? 'Another missing demo was' : `${n} other missing demos were`} found near ${name}. ${foundAs(n)}`,
    OTHERS_CANCEL: 'Only this one',
    MOVED_TITLE: 'Demos have moved',
    movedMessage: (n) => `${n === 1 ? 'A missing demo was' : `${n} missing demos were`} found somewhere else. ${foundAs(n)}`,
    MOVED_CANCEL: 'Leave as missing',
    ALL: 'All',
    useLabel: (ticked, total) => {
      if (ticked < total) return ticked === 0 ? 'Use ticked' : `Use ${ticked} of ${total}`;
      return total === 1 ? 'Use it' : `Use all ${total}`;
    },

    // The activity log.
    lookStartLog: (n) => `[project] Look again: ${n} missing ${plural(n, 'demo', 'demos')}`,
    lookEndLog: ({ back, moved, missing, ms }) => `[project] Look again: ${back} back, ${moved} at a new place, ${missing} still missing, in ${ms} ms`,
    LOOK_REPLACED_LOG: '[project] Look again: its demos left the queue meanwhile (another project, or cleared); nothing changed',
    LOOK_FAILED_LOG: '[project] Look again: the files could not be checked',
    foundLog: (found, names) => `[project] found ${found} moved ${plural(found, 'demo', 'demos')}${fewNames(names)}, asking`,
    answerLog: (used, offered) => `[project] using ${used} of ${offered} found ${plural(offered, 'demo', 'demos')}`,
    othersLog: ({ located, others, found, ms }) => `[project] located ${located}; looked near it for ${others} other missing ${plural(others, 'demo', 'demos')}: ${found} found, in ${ms} ms`,
    othersSkippedLog: (others, why) => `[project] didn't look for the ${others} other missing ${plural(others, 'demo', 'demos')}: ${why}`,
    // Why, for the log line above and for othersSkipped.
    OTHERS_SKIPPED_LOOKING: 'DoD Studio was already looking for missing demos',
    OTHERS_SKIPPED_BATCH: 'a capture batch is running',
    OTHERS_SKIPPED_OPENING: 'a project is opening',
    relocatedLog: (used, gone, ms) => `[project] pointed ${demos(used)} at the files found, ${gone} no longer usable, in ${ms} ms`,
    locateLog: (name, outcome) => `[project] Locate ${name}: ${outcome}`,
    locateRescanLog: (name, used) => `[project] Locate ${name}: another file was picked for a row whose last scan was damaged or incomplete, ${used ? 'scanned in its place' : 'not used'}`,
    locateOtherEndLog: (name, used) => `[project] Locate ${name}: a file that ends differently was picked, ${used ? 'used all the same' : 'not used'}`,
    followFailedLog: (err) => `[project] relocated demos' match and half not worked out again: ${err}`,
    SEARCH_FAILED_LOG: '[project] the search for moved demos failed; no row was changed',
  },
};
