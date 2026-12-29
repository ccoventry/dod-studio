// strings/quit.js: the question before closing, installing an update or
// restarting ends work that is running (quit_question.js). Part of the STRINGS
// catalog that ../strings.js assembles (#604).

const STOPS_AT_ONCE = 'It stops, and what it has done so far stays.';
const FINDS_NOTHING = 'It stops, and you start it again later.';
const FINISHES_FIRST = 'Studio waits for it to finish.';

export const QUIT_STRINGS = {
  QUIT: {
    TITLE: { stops: 'Studio is still working', finishes: 'Studio is still working', unsaved: 'Not saved yet' },
    // One entry per way Studio ends (QUIT_WAY); the words by what the yes does.
    WAYS: {
      close: {
        message: {
          stops: 'Closing DoD Studio ends this:',
          finishes: 'DoD Studio finishes this first, then closes:',
          unsaved: 'Closing DoD Studio loses this:',
        },
        goButton: { stops: 'Stop and close', finishes: 'Finish and close', unsaved: 'Close without saving' },
        STAY_BUTTON: 'Keep Studio open',
        ANYWAY_BUTTON: 'Close anyway',
        WAITING: 'DoD Studio closes as soon as the work has ended…',
      },
      install: {
        message: {
          stops: 'The update is downloaded. Installing it closes DoD Studio, which ends this:',
          finishes: 'The update is downloaded. Installing it closes DoD Studio, which finishes this first:',
          unsaved: 'The update is downloaded. Installing it closes DoD Studio, which loses this:',
        },
        goButton: { stops: 'Stop and install', finishes: 'Finish and install', unsaved: 'Install without saving' },
        STAY_BUTTON: 'Install later',
        ANYWAY_BUTTON: 'Install anyway',
        WAITING: 'The update installs as soon as the work has ended…',
      },
      restart: {
        message: {
          stops: 'Restarting DoD Studio ends this:',
          finishes: 'DoD Studio finishes this first, then restarts:',
          unsaved: 'Restarting DoD Studio loses this:',
        },
        goButton: { stops: 'Stop and restart', finishes: 'Finish and restart', unsaved: 'Restart without saving' },
        STAY_BUTTON: 'Restart later',
        ANYWAY_BUTTON: 'Restart anyway',
        WAITING: 'DoD Studio restarts as soon as the work has ended…',
      },
    },
    WAITING_TITLE: 'Finishing up',
    SLOW: 'This is taking a while (a slow or busy drive?). Go on anyway, and the file it is on now may be left unfinished:',
    // Each kind of work: its name, and what becomes of it on the yes. The names
    // are the app's own for it.
    WORK: {
      captureStart: { label: 'Start Capture Batch', after: 'The batch does not start.' },
      takeCheck: { label: 'Checking the takes of the last batch', after: 'Studio waits for it, so the clips you captured are marked.' },
      catchUp: { label: 'Marking the clips of an earlier batch', after: FINISHES_FIRST },
      review: { label: 'A Review in the game', after: 'It stops. The answers you gave so far stay.' },
      gameLaunch: { label: 'Opening a demo in the game', after: 'The game may open without the demo.' },
      obsTest: { label: 'Test OBS capture', after: 'It stops, and its test clip is deleted.' },
      obsRecover: { label: 'Saving a recording OBS was left with', after: FINISHES_FIRST },
      render: { label: (count) => (count === 1 ? '1 render' : `${count} renders`), after: 'The clips they are on are not finished. Your takes stay, and Studio offers the rest again when it opens.' },
      finish: { label: "Finishing the last batch's clips", after: 'They are not rendered yet. Your takes stay, for the Render tab.' },
      combine: { label: 'Combine Clips', after: 'The unfinished video is removed. A file already under its name stays as it was.' },
      relink: { label: 'Find Moved Videos', after: STOPS_AT_ONCE },
      deleteTakes: { label: 'Deleting takes', after: FINISHES_FIRST },
      tidyTakes: { label: 'Tidy Take Folders', after: FINISHES_FIRST },
      findTidyTakes: { label: 'Looking for take folders to tidy', after: FINDS_NOTHING },
      scan: { label: 'Scanning demos', after: 'It stops. Demos it has read are added, and the rest are not.' },
      rescanRecent: { label: 'Rescan recent sessions', after: 'It stops after the session it is on. Sessions already rescanned are saved.' },
      findMissing: { label: 'Looking for missing demos', after: FINDS_NOTHING },
      driveCopies: { label: 'Copying demos to this PC', after: 'It stops. Finished copies stay.' },
      split: { label: 'Split Maps', after: 'The original demo is kept. A split from the queue is finished first, so its marks move with it.' },
      repair: { label: 'Repair', after: 'It stops. The original demo is kept as it is.' },
      convert: { label: 'Protocol-47 Convert or Undo', after: 'It stops after the demo it is on. Demos already done stay done.' },
      rename: { label: 'Renaming demos', after: 'Studio waits for it, so none is left half renamed.' },
      audit: { label: 'Demo Auditor scan', after: FINDS_NOTHING },
      deleteDemos: { label: 'Deleting extra copies of demos', after: FINISHES_FIRST },
      findMultiMap: { label: 'Finding demos with several maps', after: FINDS_NOTHING },
      findDamaged: { label: 'Finding damaged demos', after: FINDS_NOTHING },
      findRenames: { label: 'Listing demos to rename', after: FINDS_NOTHING },
      findByPlayer: { label: 'Find by Player', after: FINDS_NOTHING },
      cacheAll: { label: 'Cache all', after: 'It stops. Demos already read stay ready.' },
      mapDownload: { label: 'Downloading maps', after: 'It stops. Maps already here stay.' },
      movieCopy: { label: 'Make a movie copy of dod', after: 'It stops, and the unfinished copy is deleted.' },
      hdSetup: { label: 'Downloading the HD texture tools', after: STOPS_AT_ONCE },
      hdBuild: { label: 'Building HD textures', after: 'It stops. Textures already built stay.' },
      hdPreview: { label: 'HD texture preview', after: FINDS_NOTHING },
      blender: { label: 'Blender', after: STOPS_AT_ONCE },
      overviewSave: { label: 'Saving the overview', after: FINISHES_FIRST },
      report: { label: 'Your problem report', after: FINISHES_FIRST },
      updateDownload: { label: 'Downloading the update', after: 'Studio downloads it again when you next ask.' },
      hdMapList: { label: 'The HD texture map list', after: 'Your changes are not saved. Press Save there to keep them.' },
      hdStyle: { label: 'An HD texture style', after: 'It is not saved. Press Save style there to keep it.' },
      reportText: { label: 'The problem report you are writing', after: 'It is not sent or saved. Its text goes when Studio closes.' },
    },
    /** A line of the list: the work, and the files or maps it is on. */
    itemLine({ kind, names, count }) {
      const { label } = QUIT_STRINGS.QUIT.WORK[kind];
      const text = typeof label === 'function' ? label(count) : label;
      if (names.length === 0) return text;
      const more = names.length - 1;
      return `${text}: ${names[0]}${more > 0 ? ` and ${more} more` : ''}`;
    },
    // Activity log.
    askedLog: (way, kinds, yes) => `[quit] Asked before ${{ close: 'closing', install: 'installing the update', restart: 'restarting' }[way]} with work running (${kinds.join(', ')}): ${yes ? 'the user let it go' : 'Studio stays open'}`,
    waitedLog: (ms, how) => `[quit] The work was still running after ${Math.round(ms / 1000)} s: ${{ ended: 'it ended', true: 'going on anyway', false: 'Studio stays open' }[how]}`,
    stopFailedLog: (kind, err) => `[quit] Could not ask ${kind} to stop: ${err}`,
  },
};
