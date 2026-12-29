import { describe, it, expect, vi } from 'vitest';
import {
  applyBackupFolderSettings, backupFolderSettings, changeBackupFolders, getBackupFolders, onBackupFoldersLoaded,
} from './backup_folders.js';

describe('the Backups tab\'s saved folders (#1331)', () => {
  it('takes them from a settings file, a file without them as none, and tells the page', () => {
    const loaded = vi.fn();
    onBackupFoldersLoaded(loaded);
    applyBackupFolderSettings({ backup_demo_folders: ['D:\\Demos', ' ', 3], backup_folders: ['E:\\b'] });
    expect(getBackupFolders()).toEqual({ demoFolders: ['D:\\Demos'], backupFolders: ['E:\\b'] });
    applyBackupFolderSettings({});
    expect(getBackupFolders()).toEqual({ demoFolders: [], backupFolders: [] });
    expect(loaded).toHaveBeenCalledTimes(2);
  });

  it('changes one list and saves both under their settings names', () => {
    applyBackupFolderSettings({ backup_demo_folders: ['D:\\Demos'], backup_folders: ['E:\\b'] });
    changeBackupFolders({ backupFolders: ['E:\\b', 'F:\\b'] });
    expect(backupFolderSettings()).toEqual({ backup_demo_folders: ['D:\\Demos'], backup_folders: ['E:\\b', 'F:\\b'] });
  });
});
