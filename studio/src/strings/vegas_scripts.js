// strings/vegas_scripts.js: the app's text for the Render tab's Add Scripts
// to VEGAS… window (#2067), which picks the VEGAS scripts to put in VEGAS's
// script menu and says which copies there are older than this Studio's
// (#1928). Part of the STRINGS catalog that ../strings.js assembles (#604).

const plural = (n, one, many) => (n === 1 ? one : many);
/** "A", "A and B", "A, B and C". */
const listOf = (items) => (items.length < 2 ? items.join('') : `${items.slice(0, -1).join(', ')} and ${items[items.length - 1]}`);

export const VEGAS_SCRIPTS_STRINGS = {
  VEGAS_SCRIPTS: {
    TITLE: 'Add Scripts to VEGAS',
    // Each script's title and description, by its id in native's
    // `vegas/catalogue.rs` (source-checks' vegas_catalogue.rs checks every id
    // has both).
    SCRIPTS: {
      nameplates: {
        title: 'Nameplates',
        description: "Puts each player's nameplate on a track above their clips, from the clip list Export VEGAS EDL… saves beside the EDL.",
      },
      check_my_movie: {
        title: 'Check My Movie',
        description: 'Checks a project before you render it and takes you to what looks wrong: gaps, missing nameplates, clips that start over, sound out of sync, missing media, slivers, and muted or soloed tracks.',
      },
      relink_clips: {
        title: 'Relink Clips',
        description: "Points a VEGAS project's clips at their moved or renamed videos and keeps your edit, from the list Export VEGAS Relink List… saves.",
      },
    },
    folderLine: (path) => `They go in ${path}. VEGAS Pro 14 or newer lists them under Tools > Scripting after Tools > Scripting > Rescan Script Menu Folder.`,
    READING: "Reading VEGAS's script menu…",
    readFailed: (err) => `Couldn't check the VEGAS scripts: ${err}`,
    SELECT_ALL: 'Select all',
    // The state of each script's copy in VEGAS's script menu.
    STATE_CURRENT: 'Installed',
    STATE_CURRENT_TITLE: "The copy in VEGAS's script menu is this version's.",
    STATE_DIFFERENT: 'Out of date',
    STATE_DIFFERENT_TITLE: "The copy in VEGAS's script menu isn't this version's: an older DoD Studio put it there, or it was changed by hand. VEGAS keeps running that copy until you install this one over it.",
    STATE_MISSING: 'Not installed',
    STATE_MISSING_TITLE: "Not in VEGAS's script menu.",
    STATE_IN_CLOUD: 'Online only',
    STATE_IN_CLOUD_TITLE: "This copy is on your cloud drive and not on this PC, so Studio didn't download it to compare. Install puts this version's there; on a streaming drive (Google Drive) the row keeps saying Online only.",
    // A copy under an earlier name, which VEGAS lists as a script of its own.
    oldCopy: (name) => `Old copy: ${name}`,
    OLD_COPY_TITLE: 'A copy of this script under an earlier name. VEGAS lists it as a separate script and runs that old version when you pick it.',
    REMOVE_OLD_BUTTON: 'Send to Recycle Bin',
    REMOVE_OLD_TITLE: 'Send this old copy (and its icon) to the Recycle Bin, where you can get it back. Nothing else in the folder is touched.',
    REMOVING: 'Sending the old copy to the Recycle Bin…',
    removeOldDone: (name) => `${name} is in the Recycle Bin. In VEGAS Pro use Tools > Scripting > Rescan Script Menu Folder.`,
    installButton: (n) => (n === 0 ? 'Install' : `Install ${n} ${plural(n, 'script', 'scripts')}`),
    INSTALL_NONE_TITLE: 'Tick the scripts to install.',
    INSTALL_TITLE: "Copy the ticked scripts into VEGAS's script menu, replacing the copies of those scripts there. Other scripts in the folder are left alone.",
    INSTALLING: 'Copying the scripts…',
    installDone: (n, path) => `${n} ${plural(n, 'script', 'scripts')} copied to ${path}. In VEGAS Pro use Tools > Scripting > Rescan Script Menu Folder, then pick them from Tools > Scripting.`,
    HELP_BUTTON: 'What do these do?',
    // On main: stable builds come from main, where the page lands with this
    // release. Until then a build from dev opens a page main doesn't have yet.
    HELP_URL: 'https://github.com/ccoventry/dod-studio/blob/main/docs/vegas_scripts.md',
    CLOSE: 'Close',
    // The mark on the Render tab's button when a copy needs the user.
    buttonMark: (n) => `⚠ ${n}`,
    buttonMarkTitle: (n) => `${n} of your VEGAS scripts ${plural(n, 'is', 'are')} out of date or ${plural(n, 'has an old copy', 'have old copies')} beside ${plural(n, 'it', 'them')}. Open Add Scripts to VEGAS… to update.`,
    // The notice shown once at start-up when an update adds scripts someone
    // with Studio's scripts doesn't have (vegas_new_script_notice.js).
    newScriptsNotice: (titles) => `This update adds ${plural(titles.length, 'a VEGAS script', `${titles.length} VEGAS scripts`)} you don't have yet: ${listOf(titles)}.`,
    NEW_SCRIPTS_ACTION: 'Show scripts',
  },
};
