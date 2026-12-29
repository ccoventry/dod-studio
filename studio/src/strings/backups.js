// strings/backups.js: the Demo Auditor's Backups tab (#1331).
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted, plural } from '../plural.js';

const demos = (n) => counted(n, 'demo', 'demos');
const shownAndMore = (shown, more) => `${shown.join(', ')}${more ? ` and ${more} more` : ''}`;

// How many of the demos that aren't backed up went bad.
const wentBadPart = (n) => (n ? ` (${n} went bad)` : '');

// What Read Backups Again found that is no good, for the status line.
function badParts(wentBad, noBackup) {
  const parts = [];
  if (wentBad) parts.push(`${demos(wentBad)} went bad, so keep any backup of ${plural(wentBad, 'it', 'them')} (see the list)`);
  if (noBackup) parts.push(`${counted(noBackup, 'copy', 'copies')} can't be counted on (see the list)`);
  return parts;
}

export const BACKUPS_STRINGS = {
  BACKUPS: {
    TAB: 'Backups',
    TITLE: 'Back Up Demos',
    HINT: 'See which demos have a copy in a backup folder, and copy the ones that don\'t. A backup folder can be on a USB drive, a network drive, or in a synced Google Drive, OneDrive or Dropbox folder, where Studio checks the copy on this PC and the sync program does the upload. '
      + 'Demos are only copied, never moved, replaced or deleted, and only when you press Back Up.',
    HINT_MATCHING: 'Backed up means every byte was compared on the day shown, as Studio does with each copy it makes. A drive can spoil a file later: Read Backups Again finds that. Looks backed up means a file\'s size, start and end are the demo\'s, under any name: damage in its middle would not show until you compare it in full. '
      + 'A demo that is only in Google Drive is compared in full by the checksum Drive keeps of it, with no download. '
      + 'A folder that a sync program keeps the same as the demos\' own is no backup, and neither is Google Drive\'s own view of a folder it syncs from this PC: a demo deleted in one goes in both. '
      + 'The Duplicates tab lists backups as duplicates: leave the backup folders out of its check.',

    DEMO_FOLDERS_LABEL: 'Folders with demos:',
    ADD_DEMO_FOLDER: 'Add Folder…',
    ADD_DEMO_FOLDER_DIALOG: 'Add Folders With Demos to Back Up',
    NO_DEMO_FOLDERS: 'No folders yet: add the ones your demos are in.',
    BACKUP_FOLDERS_LABEL: 'Backup folders:',
    ADD_BACKUP_FOLDER: 'Add Backup Folder…',
    ADD_BACKUP_FOLDER_DIALOG: 'Add Folders to Keep Backups In',
    NO_BACKUP_FOLDERS: 'No backup folder yet: add one on another drive.',
    REMOVE: 'Remove',
    removeLabel: (folder) => `Remove ${folder}`,
    REMOVE_TITLE: 'Take this folder off the list. Nothing in it changes.',
    // Beside a backup folder.
    freeSpace: (size) => `${size} free`,
    NOT_CONNECTED: 'Not connected',
    NOT_CONNECTED_TITLE: "Studio can't reach this folder. If it is on a USB drive or a network drive, connect that and check again.",

    CHECK_BUTTON: 'Check Backups',
    CHECK_TITLE: 'Compare the demos with the backup folders. Copies nothing.',
    CHECK_NEEDS_FOLDERS: 'Add a folder with demos and a backup folder first.',
    CANCEL_BUTTON: 'Cancel',
    COPY_BUTTON: 'Back Up',
    copyButton: (n) => `Back Up ${counted(n, 'Demo', 'Demos')}`,
    COPY_NEEDS_CHECK: 'Check the backups first.',
    copyNothing: ({ sizeOnly, looks, wentBad, byDrive = 0 }) => {
      const bad = wentBad ? `${demos(wentBad)} went bad (see the list).` : '';
      const every = `Every ${wentBad ? 'other ' : ''}demo that could be read has a match`;
      const parts = [bad];
      if (byDrive && byDrive === sizeOnly) {
        const n = byDrive + looks;
        parts.push(`${every}, but ${counted(n, 'is', 'are')} not backed up for sure. Compare ${plural(n, 'it', 'them')} in full to find out.`);
      } else if (sizeOnly) {
        parts.push(`${every}, but ${counted(sizeOnly, 'is', 'are')} matched by size only and may be ${plural(sizeOnly, 'another demo', 'other demos')}. Tick the box beside this to copy ${plural(sizeOnly, 'it', 'them')} too.`);
      } else if (looks) {
        parts.push(`${every}, but ${counted(looks, 'only looks', 'only look')} backed up. Compare ${plural(looks, 'it', 'them')} in full to be sure.`);
      } else {
        parts.unshift(bad ? 'Nothing else to copy.' : 'Every demo that could be read has a backup.');
      }
      return parts.filter(Boolean).join(' ');
    },
    COMPARE_BUTTON: 'Compare in Full',
    compareButton: (n) => `Compare ${counted(n, 'Demo', 'Demos')} in Full`,
    COMPARE_TITLE: 'Reads the demos that look backed up, those that went bad, and their copies from start to end, to be sure they are the same. A demo that Studio read whole before is not read again. Of a copy that is only in Google Drive it asks the checksum Drive keeps, so nothing is downloaded. This can take a while: a few minutes for every 100 GB on a fast drive, far longer over a network.',
    AGAIN_BUTTON: 'Read Backups Again',
    againButton: (n) => `Read ${counted(n, 'Backup', 'Backups')} Again`,
    AGAIN_TITLE: 'Reads every backed up demo and all its copies again from start to end, to find a file that went bad since. Of a file that is only in Google Drive it asks the checksum Drive keeps; others that are only in the cloud are left out. This can take a while: a few minutes for every 100 GB on a fast drive, far longer over a network.',
    SIZE_TOO: 'Also copy size matches',
    SIZE_TOO_TITLE: 'Copies the demos whose only backup was matched by its size: the demo or the backup is only in the cloud, so Studio has not compared the two',
    COPY_ASKING: 'Still looking for the backup folders…',
    COPY_NO_FOLDER: 'No backup folder is connected.',
    TARGET_LABEL: 'to',
    TARGET_TITLE: "Which backup folder gets the demos that aren't in any of them",

    COL_DEMO: 'Demo',
    COL_SIZE: 'Size',
    COL_STATE: 'Backed Up',
    COL_WHERE: 'Where',
    TABLE_EMPTY: 'Add your folders and click Check Backups.',
    NO_DEMOS: 'No demos in these folders.',
    STATE: {
      missing: 'Not backed up',
      unreadable: "Couldn't be read",
      doubt: 'Not sure',
      size: 'Size match',
      ends: 'Looks backed up',
      whole: 'Backed up',
    },
    STATE_TITLE: {
      missing: 'No .dem file in the backup folders Studio could look in is this demo. A copy inside a .zip is not looked for.',
      unreadable: "Studio couldn't read this demo, so it can't tell whether it has a backup.",
      doubt: "The file found may be this demo itself: some drives can show one file in two places, like a network drive, another program's drive or two Google accounts. Back it up to another folder to be sure of a copy.",
      size: 'Matched by size only: the demo or the backup is only in the cloud, and Studio downloads nothing to compare them. If it changed in Google Drive in the last days, check again later: Drive may not know its new contents yet.',
      ends: 'Matched by size and by how the file starts and ends. The middle was not compared: Compare in Full does that.',
    },
    WENT_BAD_TITLE: 'This demo is not what it was when Studio compared it before, so its old copies don\'t match it any more. The line beside it says what to do.',
    // Google Drive told the checksum of the file there.
    SIZE_TITLE_WITH_CHECKSUM: "Matched by size only so far: one of the two is only in Google Drive. Compare in Full reads the one on this PC and compares it with the checksum Drive keeps of the other, and downloads nothing.",
    COMPARED_BY_CHECKSUM: 'Compared in full by the checksum Google Drive keeps of the whole file: every byte is the same.',
    // `on` is the day the copy was last read, or '' when that isn't known.
    comparedWhole: (on) => `Compared in full${on ? ` on ${on}` : ''}: every byte of the copy was the same.`,
    // Under "Backed up".
    readOn: (on) => `read in full ${on}`,
    IN_CLOUD_NOTE: 'Only in the cloud: backing it up downloads it first',
    notCopied: (why) => `Not copied: ${why}`,
    DEMO_WENT_BAD: 'This demo is not what it was when Studio compared it before: it was damaged on its drive, or changed. If you have a backup of it from before, keep that and copy it over the demo. Then check the backups again and compare it in full.',
    notCompared: (why) => `Not compared: ${why}`,
    // Under a copy's path, where the row's state doesn't say it.
    COPY_NOTE: {
      ends: 'Not compared in full',
      size: 'Matched by size only',
      doubt: 'May be this demo itself',
    },

    STARTING_CHECK: 'Looking for demos…',
    listing: (folders) => `Looking for demos: ${counted(folders, 'folder', 'folders')} read`,
    comparing: (done, total) => `Comparing demos: ${done} / ${total}`,
    STARTING_COPY: 'Starting…',
    copying: (demo, of, done, total) => `Copying ${demo} of ${of}: ${done} of ${total}`,
    checking: (demo, of, done, total) => `Checking the copy of ${demo} of ${of}: ${done} of ${total}`,
    comparingOne: (demo, of) => `Comparing ${demo} of ${of} with a file that is already there`,
    STARTING_COMPARE: 'Starting…',
    comparingWhole: (demo, of, done, total) => `Comparing ${demo} of ${of} in full: ${done} of ${total}`,
    readingAgain: (demo, of, done, total) => `Reading demo ${demo} of ${of} and its backups again: ${done} of ${total}`,
    CANCELLING: 'Cancelling…',
    CANCEL_FAILED: "Couldn't cancel. Press Cancel again.",
    CHECK_CANCELLED: 'Cancelled. Nothing was listed.',

    // The status line after a check.
    checked: ({ total, backedUp, looks, sizeOnly, inDoubt, missing, unreadable, wentBad }) => {
      const parts = [`${backedUp} backed up`, `${missing} not backed up${wentBadPart(wentBad)}`];
      if (looks) parts.push(counted(looks, 'looks backed up', 'look backed up'));
      if (sizeOnly) parts.push(counted(sizeOnly, 'size match', 'size matches'));
      if (inDoubt) parts.push(`${inDoubt} not sure`);
      if (unreadable) parts.push(`${unreadable} couldn't be read`);
      return `${demos(total)}: ${parts.join(', ')}.`;
    },
    testDemos: (n) => `${counted(n, 'test demo', 'test demos')} left out.`,
    toCopy: (size, free) => (free ? `${size} to copy, ${free} free.` : `${size} to copy.`),
    noRoomForAll: (size, free, kept) => `${size} to copy, and only ${free} free: Studio copies what fits and leaves ${kept} free.`,
    notConnected: (folders) => `Not connected, so not checked: ${folders.join(', ')}.`,
    // Folders inside the listed ones: the first `shown`, and how many more.
    leftOut: (shown, more) => `Not looked in (links, or folders Studio can't open): ${shownAndMore(shown, more)}.`,
    unreadBackups: (shown, more) => `Couldn't be read, so not counted as backups: ${shownAndMore(shown, more)}.`,
    sameDrive: (folders) => `${folders.join(', ')} ${plural(folders.length, 'is', 'are')} on the same drive as the demos, so a drive that fails takes both.`,
    goneSince: (folders) => `Not connected any more: ${folders.join(', ')}.`,

    // The status line after a full compare.
    comparedAll: ({ same, wentBad, noBackup, inDoubt, failed, elapsed }) => {
      const parts = [`${counted(same, 'demo is', 'demos are')} backed up`];
      parts.push(...badParts(wentBad, 0));
      if (noBackup) parts.push(`${counted(noBackup, 'copy is', 'copies are')} no backup (see the list)`);
      if (inDoubt) parts.push(`${inDoubt} not sure`);
      if (failed) parts.push(`${demos(failed)} not compared (see the list)`);
      return `Compared in full in ${elapsed}: ${parts.join(', ')}.`;
    },
    readAgainAll: ({ same, wentBad, noBackup, inDoubt, failed, elapsed }) => {
      const parts = [`${counted(same, 'backup is', 'backups are')} still good`];
      parts.push(...badParts(wentBad, noBackup));
      if (inDoubt) parts.push(`${inDoubt} not sure`);
      if (failed) parts.push(`${counted(failed, 'file', 'files')} not read (see the list)`);
      return `Read again in ${elapsed}: ${parts.join(', ')}.`;
    },
    AGAIN_CANCELLED: 'Cancelled. What was read by then counts.',
    COMPARE_CANCELLED: 'Cancelled. The demos compared by then stay compared.',
    compareStopped: (why) => `${why} The demos compared by then stay compared.`,
    againBad: ({ wentBad, noBackup }) => badParts(wentBad, noBackup).map((part) => `${part}.`).join(' '),
    againStopped: (why) => `${why} What was read by then counts.`,
    // Follow any of the lines above.
    fromMemory: (n) => `${counted(n, 'file was', 'files were')} read from Windows' memory: the drive takes no other read.`,
    COMPARE_NOT_SAVED: "Studio couldn't save what it found. Check the backups again before you close it.",

    // The status line after a copy.
    copied: ({ made, already, wentBad, failed, elapsed }) => {
      const parts = [`${demos(made)} copied and checked in ${elapsed}`];
      if (already) parts.push(`${already} already there`);
      if (wentBad) parts.push(`${demos(wentBad)} went bad before that (see the list)`);
      if (failed) parts.push(`${failed} not copied (see the list)`);
      return `${parts.join(', ')}.`;
    },
    copyCancelled: (made) => (made
      ? `Cancelled. ${plural(made, 'The demo that was finished stays', `The ${made} demos that were finished stay`)} in the backup folder.`
      : 'Cancelled. Nothing was copied.'),
    copyStopped: (why, made) => `${why} ${made ? `${demos(made)} ${plural(made, 'was', 'were')} copied before that.` : 'Nothing was copied.'}`,

    CONFIRM_OK: 'Back Up',
    confirmCloud: (n, size) => `${demos(n)} (${size}) ${plural(n, 'is', 'are')} only in the cloud, so backing ${plural(n, 'it', 'them')} up downloads ${plural(n, 'it', 'them')} first.`,
    confirmNotLookedIn: (folders) => `The check didn't look in ${folders.join(', ')}, which ${plural(folders.length, 'wasn\'t', 'weren\'t')} connected, so demos that are only backed up there get another copy.`,
    confirmWentBad: (n) => `${demos(n)} went bad: ${plural(n, 'it isn\'t what it was', 'they aren\'t what they were')} when Studio compared ${plural(n, 'it', 'them')} before, and no good copy was found. If there is one on a drive that isn't connected, connect that and check again first.`,
    CONFIRM_QUESTION: 'Back up anyway?',

    footer: ({ total, backedUp, looks, sizeOnly, inDoubt, missing, unreadable, wentBad }) => [
      `Demos checked: ${total}`,
      `Backed up: ${backedUp}`,
      looks && `Looks backed up: ${looks}`,
      sizeOnly && `Size match: ${sizeOnly}`,
      inDoubt && `Not sure: ${inDoubt}`,
      `Not backed up: ${missing}${wentBadPart(wentBad)}`,
      unreadable && `Couldn't be read: ${unreadable}`,
    ].filter(Boolean).join(' | '),

    // Closing Studio while a backup runs (backup_close_prompt.js).
    CLOSE_TITLE: 'Backup running',
    CLOSE_MESSAGE: 'Demos are being backed up. Closing stops that; the copies already finished stay, and the next check finds the demos still to copy.',
    CLOSE_BUTTON: 'Stop and close',
    KEEP_OPEN_BUTTON: 'Keep Studio open',
    closeLogLine: (closed) => `Close asked while demos were backed up: ${closed ? 'stopping the backup, then closing' : 'kept Studio open'}`,
  },
};
