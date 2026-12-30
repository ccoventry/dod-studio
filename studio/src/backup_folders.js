// backup_folders.js
// The Backups tab's two lists of folders (#1331), saved with the app settings:
// the ones the demos are in and the ones the backups go to. settings_sync.js
// saves and loads them, folder_list.js draws them.

let demoFolders = [];
let backupFolders = [];
let onLoaded = () => {};

const texts = (value) => (Array.isArray(value) ? value.filter((v) => typeof v === 'string' && v.trim()) : []);

export const getBackupFolders = () => ({ demoFolders, backupFolders });

/** The user changed a list; the caller saves the settings. */
export function changeBackupFolders(lists) {
  ({ demoFolders, backupFolders } = { demoFolders, backupFolders, ...lists });
}

/** The two lists under their names in the settings file. */
export function backupFolderSettings() {
  return { backup_demo_folders: demoFolders, backup_folders: backupFolders };
}

/** Takes the lists from a loaded settings file and tells the page. */
export function applyBackupFolderSettings(settings) {
  demoFolders = texts(settings?.backup_demo_folders);
  backupFolders = texts(settings?.backup_folders);
  onLoaded();
}

/** Runs `listener` when a settings file's lists arrive. */
export function onBackupFoldersLoaded(listener) {
  onLoaded = listener;
}
