// setup_wiring.js
// Glue for the first-run Setup window and the Highlights page's checklist card
// (#599): gathers what is set (paths, HLAE's FFmpeg, folders with their free
// space, demos) into one snapshot, redraws both from it, and runs their
// actions against the same fields and lists Configuration edits, so the two
// never hold separate copies of a setting.
import { pickPath } from './pick_path.js';
import { openUrl } from '@tauri-apps/plugin-opener';
import {
  calculateExportPoolSpace,
  captureFolderDrives,
  checkHlaeFfmpeg,
  diagnoseExecutablePaths,
  enginePacketEntityLimit,
  gameFolderLanguageFile,
  listGameFolders,
  revealInExplorer,
} from './ipc_bridge.js';
import { getGameFolder, refreshGameFolderList } from './game_folder_ui.js';
import { isListedFolder } from './game_folder.js';
import { createMovieCopy } from './movie_copy_ui.js';
import { refreshPathWarnings, refreshHlaeFfmpegStatus, linkHlaeToFfmpeg } from './config_wiring.js';
import { switchNavTab, setCaptureDetailSubtab } from './nav.js';
import { staleIni, overrideIsSet } from './hlae_ffmpeg_status.js';
import { EXE_NAMES, wrongExeName, setupChecklist, shouldOpenSetupAtLaunch, engineBuild, folderSpaces } from './setup_checklist.js';
import { renderSetupCard } from './setup_card.js';
import { prefillSingleInstall } from './install_picker.js';
import { createSetupWindow, exeProblem } from './setup_window.js';
import { isAnyDialogOpen } from './themed_confirm.js';
import { TURN_POLL_MS, waitMs } from './themed_confirm_turn.js';
import { follow } from './follow.js';
import { renderSetupLine } from './setup_line.js';
import { setupWasRead, shareSetup } from './setup_shared.js';
import { applyClipSettings, clipsUse, closeSetup, isSetupClosed, kindOfUse, neverAskSetupUse, onSetupUsePicked, readSetupUse, setSetupUse } from './setup_use.js';
import { isNewUiShown, newUiStarted } from './new_ui_switch.js';
import { newerHlaeFor, startHlaeChecks } from './hlae_update.js';
import { effectiveSetting } from './project_settings.js';
import { STRINGS } from './strings.js';

const value = (sel) => document.querySelector(sel)?.value?.trim() || '';

/**
 * @param {object} deps
 *   getDemos, getScanPaths, getTargetDrives, getRenderExportDirs: main.js state.
 *   captureFolders, renderFolders: { add(path), remove(path) } on the two
 *     list editors, so Configuration's lists stay the one source.
 *   addDemoFolder(folder): queue_scan.js's scan-and-remember.
 *   persistAppSettings(): settings_sync.js.
 *   dismissed: the saved setup_dismissed setting.
 * @returns {{ refresh, start, isDismissed }}
 */
export function createSetup({
  getDemos,
  getScanPaths,
  getTargetDrives,
  getRenderExportDirs,
  captureFolders,
  renderFolders,
  addDemoFolder,
  persistAppSettings,
  dismissed = false,
}) {
  let setupDismissed = !!dismissed;
  let snapshot = {
    hlPath: '', hlaePath: '', targetDrives: [], renderExportDirs: [],
    demoCount: 0, pinnedFolders: [], ffmpegUsable: null,
  };
  // A slow refresh must not overwrite a newer one's answer, and answers with it.
  let latest = null;
  // Whether `snapshot` holds an answer yet.
  let gathered = false;

  // Each folder with the drive its line names, past a junction (#2056), and
  // its free space.
  const freeSpace = (paths) => folderSpaces(paths, {
    drivesOf: captureFolderDrives,
    freeOf: (path) => calculateExportPoolSpace([path]),
  });

  async function gather() {
    const hlPath = value('#hl-path-input');
    const hlaePath = value('#hlae-path-input');
    let states = [];
    try {
      states = await diagnoseExecutablePaths([hlPath, hlaePath]);
    } catch {
      // Logged by the bridge; an unknown state trusts the typed path.
    }
    const [hlState, hlaeState] = states;
    const hlBuild = hlPath && hlState === 'ok' ? engineBuild(await enginePacketEntityLimit(hlPath)) : null;
    let gameFolders = [];
    let gameFolderLanguage = null;
    if (hlPath && hlState === 'ok') {
      try {
        gameFolders = (await listGameFolders(hlPath)) || [];
      } catch {
        // Logged by the bridge; the step says to pick hl.exe first.
      }
      // A dod copy without its <folder>_<language>.txt (#925), checked only
      // when the folder is there: a missing one gets gameFolderMissing.
      if (isListedFolder(gameFolders, getGameFolder())) {
        gameFolderLanguage = await gameFolderLanguageFile(hlPath, getGameFolder());
      }
    }
    let ffmpegUsable = null;
    let ffmpegCanLink = false;
    let appFfmpeg;
    let appFfmpegProblem = null;
    let hlaeBundledFfmpeg = null;
    let hlaeStaleIni = null;
    if (hlaePath && hlaeState === 'ok') {
      try {
        const result = await checkHlaeFfmpeg(hlaePath, value('#ffmpeg-override-path-input') || 'ffmpeg', hlPath);
        ffmpegUsable = !!result?.usable;
        ffmpegCanLink = !!result?.can_link;
        appFfmpeg = result?.app_ffmpeg || '';
        // A picked path that is not there says so, naming it (#1658); with
        // nothing picked, an empty row is the PATH message.
        const picked = value('#ffmpeg-override-path-input').trim();
        const named = overrideIsSet(picked);
        appFfmpegProblem = result?.app_ffmpeg || named ? (result?.app_ffmpeg_problem || null) : null;
        hlaeBundledFfmpeg = result?.state?.state === 'bundled' ? (result.state.path || null) : null;
        hlaeStaleIni = staleIni(result);
      } catch {
        ffmpegUsable = false;
      }
    }
    // Another program's .exe has a version too, but not HLAE's.
    const isHlae = hlaePath && hlaeState === 'ok' && !wrongExeName(hlaePath, EXE_NAMES.hlae);
    const newerHlae = isHlae ? await newerHlaeFor(hlaePath) : null;
    const [targetDrives, renderExportDirs] = await Promise.all([
      freeSpace(getTargetDrives()),
      freeSpace(getRenderExportDirs()),
    ]);
    return {
      hlPath, hlState, hlaePath, hlaeState, newerHlae, hlBuild, ffmpegUsable, ffmpegCanLink,
      gameFolder: getGameFolder(), gameFolders, gameFolderLanguage,
      appFfmpeg, appFfmpegProblem, hlaeBundledFfmpeg, hlaeStaleIni,
      targetDrives, renderExportDirs,
      demoCount: (getDemos() || []).length,
      pinnedFolders: [...(getScanPaths() || [])],
    };
  }

  const card = document.querySelector('#setup-card');
  const tableWrapper = card?.parentElement?.querySelector('.table-wrapper');

  /** The snapshot with the answer to the new look's question; today's look has none. */
  const current = () => ({ ...snapshot, use: isNewUiShown() ? readSetupUse() : 'capture' });

  /** What is missing, on Demos: today's checklist, or the new look's line. The answer
   *  is whether it stands in for the empty queue. */
  function drawCard(checklist) {
    const line = isNewUiShown();
    card?.classList.toggle('setup-line', line);
    if (!line) return renderSetupCard(card, { checklist, snapshot }, { fix, open: openWindow });
    if (card) renderSetupLine(card, checklist, () => openWindow(setupChecklist(current()).nextIndex));
    return false;
  }

  function draw() {
    const checklist = setupChecklist(current());
    const showing = drawCard(checklist);
    // The card stands in for the empty queue rather than sitting above it.
    if (tableWrapper) tableWrapper.style.display = showing && snapshot.demoCount === 0 ? 'none' : '';
    win.render();
    setupWasRead();
    return checklist;
  }

  function refresh() {
    const mine = gather().then((next) => {
      if (mine !== latest) return latest;
      snapshot = next;
      gathered = true;
      return draw();
    });
    latest = mine;
    return mine;
  }

  // Configuration's own fields, so both Browse buttons share a start.
  const EXE_FIELDS = {
    '#hl-path-input': 'config.hl',
    '#hlae-path-input': 'config.hlae',
    '#ffmpeg-override-path-input': 'config.ffmpeg',
  };

  async function pickExe(inputSel, title) {
    let selected = null;
    try {
      selected = await pickPath({
        field: EXE_FIELDS[inputSel],
        current: document.querySelector(inputSel)?.value?.trim(),
        multiple: false,
        filters: [{ name: STRINGS.MAIN.EXECUTABLE_FILTER_NAME, extensions: ['exe'] }],
        title,
      });
    } catch (err) {
      console.error('Error opening the executable picker:', err);
    }
    await setExe(inputSel, Array.isArray(selected) ? selected[0] : selected);
  }

  async function setExe(inputSel, path) {
    if (!path) return;
    const input = document.querySelector(inputSel);
    if (input) {
      input.value = path;
      // The game path's other readers (the packet-entity limit, the config
      // warnings) listen for this.
      input.dispatchEvent(new Event('change'));
    }
    await persistAppSettings();
    await refreshPathWarnings();
    await refreshHlaeFfmpegStatus();
    await refresh();
  }

  async function pickFolder(field, title) {
    try {
      const selected = await pickPath({ field, directory: true, multiple: false, title });
      return (Array.isArray(selected) ? selected[0] : selected) || null;
    } catch (err) {
      console.error('Error opening the folder picker:', err);
      return null;
    }
  }

  const folders = {
    captures: { list: captureFolders, field: 'capture.output_folder', title: () => STRINGS.MAIN.SELECT_CAPTURE_OUTPUT_DIR_TITLE },
    renders: { list: renderFolders, field: 'render.export_folder', title: () => STRINGS.MAIN.SELECT_RENDER_EXPORT_DIR_TITLE },
  };

  async function addFolder(kind) {
    const path = await pickFolder(folders[kind].field, folders[kind].title());
    if (path) folders[kind].list.add(path);
    await refresh();
  }

  async function removeFolder(kind, path) {
    folders[kind].list.remove(path);
    await refresh();
  }

  async function pickAndScanDemos() {
    const folder = await pickFolder('queue.add_folder', STRINGS.MAIN.SELECT_DEMO_FOLDER_TITLE);
    if (folder) await addDemoFolder(folder);
    await refresh();
  }

  // Through Configuration's own Game Folder list, which saves it and runs
  // its checks.
  async function setGameFolder(name) {
    const select = document.querySelector('#config-game-folder');
    if (select && name) {
      select.value = name;
      select.dispatchEvent(new Event('change'));
    }
    await refreshPathWarnings();
    await refresh();
  }

  // Make a movie copy (#939): the new folder joins the Game Folder's list,
  // then is picked there.
  const movieCopy = createMovieCopy({
    getHlPath: () => value('#hl-path-input'),
    onDone: async (folder) => {
      await refreshGameFolderList();
      await setGameFolder(folder);
    },
  });

  /** Setup as it was before the question: today's look, and in the new one someone who
   *  was never asked. */
  const isTodays = () => current().use === 'capture';

  /** Setup is done with, for now or for good: the new look opens it by itself no more. */
  function closeInNewLook() {
    if (!isTodays()) closeSetup();
  }

  const openHlaePage = () => openUrl(STRINGS.SETUP.HLAE_URL).catch((err) => console.error('Error opening the HLAE page:', err));

  const win = createSetupWindow({
    getSnapshot: current,
    pickHl: () => pickExe('#hl-path-input', STRINGS.MAIN.SELECT_HL_EXE_TITLE),
    pickHlae: () => pickExe('#hlae-path-input', STRINGS.MAIN.SELECT_HLAE_EXE_TITLE),
    linkFfmpeg: async () => { await linkHlaeToFfmpeg(); await refresh(); },
    openHlaePage,
    openNewerHlaePage: () => {
      const url = snapshot.newerHlae?.url;
      if (url) openUrl(url).catch((err) => console.error("Error opening the newer HLAE's page:", err));
    },
    // Fills Configuration's FFmpeg Override Path, the one setting Render,
    // Finish clips and the HLAE link all read.
    pickFfmpeg: () => pickExe('#ffmpeg-override-path-input', STRINGS.MAIN.SELECT_FFMPEG_EXE_TITLE),
    useHlaeFfmpeg: () => setExe('#ffmpeg-override-path-input', snapshot.hlaeBundledFfmpeg),
    setGameFolder,
    openMovieCopy: () => movieCopy.open(),
    showLanguageFile: () => {
      const path = snapshot?.gameFolderLanguage?.show;
      if (path) revealInExplorer(path).catch(() => {}); // revealInExplorer already toasts and logs the failure
    },
    openFfmpegPage: () => openUrl(STRINGS.SETUP.FFMPEG_URL).catch((err) => console.error('Error opening the FFmpeg page:', err)),
    addFolder,
    removeFolder,
    pickDemoFolder: () => pickFolder('queue.add_folder', STRINGS.MAIN.SELECT_DEMO_FOLDER_TITLE),
    answer: async (use, { forClips }) => {
      const before = readSetupUse();
      setSetupUse(use);
      applyClipSettings(use, { before, forClips });
      draw();
      await persistAppSettings();
    },
    onSkip: async () => {
      setupDismissed = true;
      closeInNewLook();
      await persistAppSettings();
    },
    onLeave: async () => {
      if (isTodays()) return;
      closeSetup();
      await persistAppSettings();
    },
    onFinish: async (demoFolder) => {
      // Finishing re-arms the launch check, so a required path that goes
      // missing later brings the window back.
      setupDismissed = false;
      closeInNewLook();
      // Someone who set Studio up in today's look isn't asked in the new one.
      if (readSetupUse() === '') neverAskSetupUse();
      await persistAppSettings();
      switchNavTab('workspace');
      setCaptureDetailSubtab('highlights');
      if (demoFolder && !(getScanPaths() || []).includes(demoFolder)) await addDemoFolder(demoFolder);
      await refresh();
    },
  });

  function openWindow(step) {
    win.open(step);
    refresh();
  }

  function fix(key) {
    if (key === 'hl') pickExe('#hl-path-input', STRINGS.MAIN.SELECT_HL_EXE_TITLE);
    else if (key === 'hlae') pickExe('#hlae-path-input', STRINGS.MAIN.SELECT_HLAE_EXE_TITLE);
    else if (key === 'captures' || key === 'renders') addFolder(key);
    else if (key === 'demos') pickAndScanDemos();
    else openWindow(key);
  }

  // Configuration's own Browse buttons set these without a change event; the
  // window regaining focus after their picker closes covers those.
  for (const sel of ['#hl-path-input', '#hlae-path-input', '#ffmpeg-override-path-input']) {
    document.querySelector(sel)?.addEventListener('change', () => refresh());
  }
  window.addEventListener('focus', () => refresh());
  // The two looks draw what is missing in their own way: as one takes the other's
  // place, but for the first time once there is something to draw.
  let drawnNew = isNewUiShown();
  follow([document.documentElement], { attributeFilter: ['class'] }, () => {
    if (drawnNew === isNewUiShown()) return;
    drawnNew = !drawnNew;
    if (gathered) draw();
  });
  onSetupUsePicked(async (use) => {
    setSetupUse(use);
    // An answer given in Settings brings no Setup up at the next start.
    closeSetup();
    draw();
    await persistAppSettings();
  });

  document.querySelector('#setup-menu-btn')?.addEventListener('click', async () => {
    const checklist = await refresh();
    openWindow(checklist.nextIndex);
  });

  /** First draw at launch; opens the window when something required is
   *  missing and setup was not skipped, and in the new look only for a fresh
   *  install, on its question. On a PC with one Half-Life install
   *  and no hl.exe set yet, its hl.exe is filled in first (#931), and the
   *  window opens on that step so the user sees what was picked. */
  async function start() {
    await newUiStarted();
    const prefilled = await prefillSingleInstall().catch(() => false);
    let checklist = await refresh();
    // Before anything here that can return: the setting's box is wired by it too.
    startHlaeChecks({ persist: persistAppSettings, onChange: refresh });
    // Set up already, before there was a question or without Setup: nothing to ask.
    if (readSetupUse() === '' && setupChecklist({ ...snapshot, use: 'capture' }).allRequiredDone) {
      neverAskSetupUse();
      checklist = draw();
      await persistAppSettings();
    }
    if (isNewUiShown()) {
      if (isTodays() || isSetupClosed()) return;
      // Everything the answer needs is there, though Finish was never pressed.
      if (checklist.allRequiredDone) {
        closeSetup();
        await persistAppSettings();
        return;
      }
    }
    // Not when it was opened from the menu meanwhile, or is done, skipped or left since.
    const wanted = () => !win.isOpen() && !(isNewUiShown() && isSetupClosed())
      && shouldOpenSetupAtLaunch(setupChecklist(current()), setupDismissed);
    // One start-up window at a time: a question that came first (OBS left recording,
    // interrupted renders) is answered first, and Setup would open beneath or over it.
    while (wanted() && isAnyDialogOpen()) await waitMs(TURN_POLL_MS);
    if (!wanted()) return;
    checklist = setupChecklist(current());
    openWindow(prefilled && checklist.steps[checklist.nextIndex].key !== 'use' ? 'hl' : checklist.nextIndex);
  }

  /** The steps of `keys` a capture or render can't do without that aren't done, whatever
   *  Studio is used for. A folder that is only out of reach is Start's to say, and one the
   *  open project has of its own is enough (#1085). */
  function missing(keys) {
    if (!gathered) return [];
    const { steps } = setupChecklist({ ...snapshot, use: 'capture' });
    const folderLists = {
      captures: effectiveSetting('target_drives', snapshot.targetDrives),
      renders: effectiveSetting('render_export_dirs', snapshot.renderExportDirs),
    };
    return steps.filter(({ key, done }) => keys.includes(key) && !done && !folderLists[key]?.length).map(({ key }) => key);
  }

  /** What a step is set to, as text, with what is wrong with it. */
  const valueOf = (key) => ({
    hlae: snapshot.hlaePath && [snapshot.hlaePath, exeProblem(snapshot.hlaePath, snapshot.hlaeState, EXE_NAMES.hlae)].filter(Boolean).join('. '),
    captures: snapshot.targetDrives.map(({ path }) => path).join(', '),
    renders: snapshot.renderExportDirs.map(({ path }) => path).join(', '),
  })[key];

  /** Someone who captures after all: Setup asks for those steps from now on. */
  async function useForClips() {
    const use = readSetupUse();
    if (use !== '' && kindOfUse(use) === 'capture') return;
    setSetupUse(clipsUse());
    closeSetup();
    draw();
    await persistAppSettings();
  }

  shareSetup({ missing, valueOf, fix, useForClips, openHlaePage, openAt: openWindow });

  return { refresh, start, isDismissed: () => setupDismissed, isOpen: () => win.isOpen() };
}
