// Demos on Google Drive (#1993): the question before the game plays them, the
// copy's progress and what became of it.

import { counted, plural } from '../plural.js';

const demos = (n) => counted(n, 'demo', 'demos');
// How many demos a toast names before it says how many more there are.
const NAMED = 3;

export const LOCAL_COPIES_STRINGS = {
  LOCAL_COPIES: {
    title: (n) => (n === 1 ? 'This demo is on Google Drive' : `${n} demos are on Google Drive`),
    message: (n) => 'The game reads demos from Google Drive very slowly: one can take minutes to load, and plays choppy while it does. '
      + `Studio can copy ${plural(n, 'it', 'them')} to this PC and use the ${plural(n, 'copy', 'copies')} in this project from now on. `
      + `The ${plural(n, 'original stays', 'originals stay')} on Google Drive.`,
    FOLDER_LABEL: 'Copy to',
    NO_FOLDER: 'No folder picked',
    CHANGE: 'Change…',
    CHANGE_TITLE: 'Pick the folder the copies go to. Studio remembers it.',
    PICK_TITLE: 'Copy demos to',
    COPY: 'Copy to this PC',
    PLAY_ANYWAY: 'Play from Drive anyway',
    PLAY_ANYWAY_TITLE: "Studio won't ask about these demos again until it is restarted.",
    CANCEL: 'Cancel',

    // The line under the folder: what the copies need, or why they can't go there.
    CHECKING_ROOM: 'Checking the free space…',
    room: (needed, free) => `${needed} to copy, ${free} free.`,
    roomUnknown: (needed) => `${needed} to copy.`,
    NOTHING_TO_COPY: 'Files with the same names and sizes are already there. Studio uses them if they are the same demos.',
    noRoom: (needed, free, spare) => `Not enough space: ${needed} to copy, ${free} free (Studio leaves ${spare} spare). Pick a folder on another drive.`,
    PICK_A_FOLDER: 'Pick a folder on this PC.',
    FOLDER_GONE: "That folder isn't there any more. Pick another.",
    FOLDER_ON_DRIVE: 'That folder is on Google Drive too. Pick one on this PC.',

    // While it copies.
    copyingTitle: (n) => `Copying ${demos(n)} to this PC`,
    copying: (file, done, total) => `${file}: ${done} of ${total}`,
    copyingOneOf: (file, demo, of, done, total) => `${file} (${demo} of ${of}): ${done} of ${total}`,
    comparing: (file, done, total) => `Checking the ${file} that is already there: ${done} of ${total}`,
    STARTING: 'Starting the copy…',
    CANCELLING: 'Stopping…',

    copiedToast: (n, folder) => `This project now uses the ${plural(n, 'copy', `${n} copies`)} in ${folder}.`,
    // `finished`: how many were copied before Cancel, which the project uses.
    cancelledToast: (finished) => (finished > 0
      ? `Stopped. The project uses the ${plural(finished, 'copy that was', `${finished} copies that were`)} finished. Nothing was started.`
      : 'Stopped. Nothing was started.'),
    STILL_STOPPING: "The copy hasn't stopped yet: Google Drive or the disk isn't answering. It ends by itself. Nothing was started.",
    failedToast: (failed) => {
      const named = failed.slice(0, NAMED).map(({ why }) => `${why.replace(/\.$/, '')}.`).join(' ');
      const more = failed.length > NAMED ? ` And ${failed.length - NAMED} more: the activity log (View Logs) has them.` : '';
      return `${demos(failed.length)} couldn't be copied, so nothing was started. ${named}${more}`;
    },
    couldNotStart: (why) => `The demos couldn't be copied: ${why}`,
    QUEUE_CHANGED: 'The project changed while its demos were copied, so nothing was started. Try again.',
    IN_USE_SINCE: 'A review or capture in the game started using these demos while they were copied, so the project still uses the ones on Google Drive. '
      + 'Nothing was started. Try again when it ends: Studio uses the copies it made.',

    lookFailedLog: (err) => `[local copies] couldn't tell which demos are on Google Drive, so they play where they are: ${err}`,
    inUseLog: (n) => `[local copies] not asked about ${demos(n)} on Google Drive: a review or capture in the game is using ${plural(n, 'it', 'them')}`,
    askedLog: (n, answer) => `[local copies] ${demos(n)} on Google Drive: ${answer}`,
    ANSWER_COPY: 'copy to this PC',
    ANSWER_PLAY: 'play from Drive',
    ANSWER_CANCEL: 'cancelled',
  },
};
