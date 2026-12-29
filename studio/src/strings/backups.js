// strings/backups.js: the Demo Auditor's Backups tab (#1331).
// Part of the STRINGS catalog that ../strings.js assembles (#604).

import { counted, plural } from '../plural.js';

const demos = (n) => counted(n, 'demo', 'demos');

export const BACKUPS_STRINGS = {
  BACKUPS: {
    TAB: 'Backups',
    TITLE: 'Back Up Demos',
    HINT: 'See which demos have a copy in a backup folder, and copy the ones that don\'t. A backup folder can be on a USB drive, a network drive, or in a synced Google Drive, OneDrive or Dropbox folder. '
      + 'Demos are only copied, never moved, replaced or deleted, and only when you press Back Up.',

    DEMO_FOLDERS_LABEL: 'Folders with demos:',
    ADD_DEMO_FOLDER: 'Add Folder…',
    ADD_DEMO_FOLDER_DIALOG: 'Add Folders With Demos to Back Up',
    NO_DEMO_FOLDERS: 'No folders yet: add the ones your demos are in.',
    BACKUP_FOLDERS_LABEL: 'Backup folders:',
    ADD_BACKUP_FOLDER: 'Add Backup Folder…',
    ADD_BACKUP_FOLDER_DIALOG: 'Add Folders to Keep Backups In',
    NO_BACKUP_FOLDERS: 'No backup folder yet: add one on another drive.',
    REMOVE: 'Remove',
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
    COPY_NOTHING: 'Every demo that could be read has a backup.',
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
      size: 'Size match',
      contents: 'Backed up',
    },
    STATE_TITLE: {
      missing: 'None of the connected backup folders has this demo.',
      unreadable: "Studio couldn't read this demo, so it can't tell whether it has a backup.",
      size: 'Matched by size only: the file is only in the cloud, and Studio downloads nothing to compare it.',
      contents: 'Matched by size and by how the file starts and ends, so a renamed copy counts.',
    },
    IN_CLOUD_NOTE: 'Only in the cloud: backing it up downloads it first',
    notCopied: (why) => `Not copied: ${why}`,

    STARTING_CHECK: 'Looking for demos…',
    listing: (folders) => `Looking for demos: ${counted(folders, 'folder', 'folders')} read`,
    comparing: (done, total) => `Comparing demos: ${done} / ${total}`,
    STARTING_COPY: 'Starting…',
    copying: (demo, of, done, total) => `Copying ${demo} of ${of}: ${done} of ${total}`,
    checking: (demo, of, done, total) => `Checking the copy of ${demo} of ${of}: ${done} of ${total}`,
    comparingOne: (demo, of) => `Comparing ${demo} of ${of} with a file that is already there`,
    CANCELLING: 'Cancelling…',
    CHECK_CANCELLED: 'Cancelled. Nothing was listed.',

    // The status line after a check.
    checked: ({ total, backedUp, sizeOnly, missing, unreadable }) => {
      const parts = [`${backedUp} backed up${sizeOnly ? ` (${sizeOnly} by size only)` : ''}`, `${missing} not backed up`];
      if (unreadable) parts.push(`${unreadable} couldn't be read`);
      return `${demos(total)}: ${parts.join(', ')}.`;
    },
    toCopy: (size, free) => (free ? `${size} to copy, ${free} free.` : `${size} to copy.`),
    noRoomForAll: (size, free) => `${size} to copy, and only ${free} free: Studio copies what fits.`,
    notLookedIn: (folders) => `Not connected, so not checked: ${folders.join(', ')}.`,

    // The status line after a copy.
    copied: ({ made, already, failed, elapsed }) => {
      const parts = [`${demos(made)} copied and checked in ${elapsed}`];
      if (already) parts.push(`${already} already there`);
      if (failed) parts.push(`${failed} not copied (see the list)`);
      return `${parts.join(', ')}.`;
    },
    copyCancelled: (made) => (made
      ? `Cancelled. ${plural(made, 'The demo that was finished stays', `The ${made} demos that were finished stay`)} in the backup folder.`
      : 'Cancelled. Nothing was copied.'),
    copyStopped: (why, made) => `${why} ${made ? `${demos(made)} ${plural(made, 'was', 'were')} copied before that.` : 'Nothing was copied.'}`,

    CONFIRM_OK: 'Back Up',
    confirmCloud: (n, size) => `${demos(n)} (${size}) ${plural(n, 'is', 'are')} only in the cloud, so backing ${plural(n, 'it', 'them')} up downloads ${plural(n, 'it', 'them')} first.`,
    confirmNotConnected: (folders) => `${plural(folders.length, 'A backup folder isn\'t', 'Some backup folders aren\'t')} connected (${folders.join(', ')}), so demos that are only backed up there get another copy.`,
    CONFIRM_QUESTION: 'Back up anyway?',

    footer: ({ total, backedUp, missing }) => `Demos checked: ${total} | Backed up: ${backedUp} | Not backed up: ${missing}`,
  },
};
