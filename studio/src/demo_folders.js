// demo_folders.js
// The demo folder lists the settings file keeps: the pinned folders (shared
// by Capture Studio's scan paths and the Demo Analyzer Explorer's Pinned
// tier, app-wide as in dev), the Explorer's Recent tier, its per-subfolder
// demo-count toggle and its sidebar width. Kept out of main.js, which only
// wires (#683).

import { initAnalyzerPane, refreshAnalyzerFolders, refreshAnalyzerQuickLinks } from './analyzer_pane.js';
import { pinnedFoldersOnly } from './project_paths.js';
import { startShowTestDemos } from './test_demos_setting.js';

/** @param {object} app  persist() saves the settings file; getGamePath() is
 *  the hl.exe path as typed now (the Demo Analyzer checks maps against it). */
export function createDemoFolders({ persist, getGamePath }) {
  let pinned = [];
  // Most-recent-first, capped at 10: mirrors dev's `settings.demo_folder_history`
  // (docs/archive/tauri_parity_audit.md Area 3).
  let history = [];
  // Gates the Explorer tree's per-subfolder demo-count badge; dev's
  // `settings.scan_folders_for_demos`, default false.
  let scanFoldersForDemos = false;
  let explorerWidth = 260;

  /**
   * Fills the lists from a loaded settings file. Returns true when the saved
   * pinned list held single demo files (older builds' + Add Demo Files added
   * one path per demo), so the cleaned list is written back once.
   */
  function load(settings) {
    let cleaned = false;
    if (Array.isArray(settings.pinned_folders) && settings.pinned_folders.length > 0) {
      pinned = pinnedFoldersOnly(settings.pinned_folders);
      if (pinned.length !== settings.pinned_folders.length) cleaned = true;
    }
    if (Array.isArray(settings.demo_folder_history) && settings.demo_folder_history.length > 0) {
      history = [...settings.demo_folder_history];
    }
    scanFoldersForDemos = !!settings.scan_folders_for_demos;
    if (settings.analyzer_explorer_width) explorerWidth = settings.analyzer_explorer_width;
    return cleaned;
  }

  // Recent tier: push-front, dedupe, truncate to 10, as dev does.
  async function recordVisit(folder) {
    history = history.filter((f) => f !== folder);
    history.unshift(folder);
    if (history.length > 10) history.length = 10;
    await persist();
  }

  // Pinning or unpinning from the Explorer only saves the path; it doesn't
  // start Capture Studio's highlight scan. A pinned/recent folder that no
  // longer exists is dropped from Recent when clicked, as dev's Quick Links do.
  function startAnalyzerPane() {
    initAnalyzerPane({
      getGamePath,
      getPinnedFolders: () => pinned,
      pinFolder: async (folder) => {
        if (!pinned.includes(folder)) {
          pinned.push(folder);
          await persist();
        }
      },
      unpinFolder: async (folder) => {
        pinned = pinned.filter((f) => f !== folder);
        await persist();
      },
      getDemoFolderHistory: () => history,
      recordDemoFolderVisit: recordVisit,
      forgetDemoFolderVisit: async (folder) => {
        if (history.includes(folder)) {
          history = history.filter((f) => f !== folder);
          await persist();
        }
      },
      getScanFoldersForDemos: () => scanFoldersForDemos,
      setScanFoldersForDemos: async (enabled) => { scanFoldersForDemos = enabled; await persist(); },
      getAnalyzerExplorerWidth: () => explorerWidth,
      setAnalyzerExplorerWidth: async (px) => { explorerWidth = px; await persist(); },
    });
    // The setting changes what every folder of the Explorer lists (#2135).
    startShowTestDemos({ persist, onSaved: refreshAnalyzerFolders });
  }

  return {
    load,
    pinned: () => pinned,
    // Pinned and Recent: + Add Folder fills Recent, not the pins (#533).
    all: () => [...pinned, ...history],
    /**
     * Puts a folder on top of Recent from outside the Explorer (+ Add Folder,
     * dropped folders) and redraws the Explorer's Recent list, which was
     * already drawn and otherwise stays stale until something else redraws
     * it. The Explorer's own visits redraw it themselves.
     */
    recordVisit: async (folder) => {
      await recordVisit(folder);
      refreshAnalyzerQuickLinks();
    },
    /** Drops `drop` from the pins (the pinned review, #533) and saves. */
    unpin: (drop) => { pinned = pinned.filter((f) => !drop.includes(f)); refreshAnalyzerQuickLinks(); return persist(); },
    /** The fields settings_sync.js writes. */
    settingsState: () => ({ scanPaths: pinned, demoFolderHistory: history, scanFoldersForDemos, analyzerExplorerWidth: explorerWidth }),
    startAnalyzerPane,
  };
}
