// Tidy Take Folders (#1527): the Render tab's one-off clean-up of take folders
// older versions of Studio left holding only dodstudio_take.json.
//
// Pick a folder, look (the backend only reads), confirm with every folder
// that would go and every one left alone, then tidy. What may go, keeping
// each record in app data and the activity-log lines are the backend's
// (`take_tidy_manager.rs`, `native::hlcr::take_tidy`).
import { listen as tauriListen } from '@tauri-apps/api/event';
import { findJsonOnlyTakeFolders, tidyJsonOnlyTakeFolders, cancelTakeTidyLook } from './ipc_bridge.js';
import { pickPath } from './pick_path.js';
import { themedConfirm } from './themed_confirm.js';
import { showToast } from './toast.js';
import { hideBar, showBar } from './progress_view.js';
import { STRINGS } from './strings.js';

export const TIDY_STEP = { LOOKING: 'looking', TIDYING: 'tidying' };

/** The line under the bar. */
export function progressLine(step, done, total) {
  return step === TIDY_STEP.TIDYING
    ? STRINGS.RENDER.tidyTakesTidying(done, total)
    : STRINGS.RENDER.tidyTakesLooking(done);
}

/** The bar: real progress while tidying; it slides while looking, since the
 *  number of folders isn't known until the walk ends. */
export function progressBar(step, done, total) {
  if (step === TIDY_STEP.TIDYING && total > 0) {
    return { pct: Math.round((done / total) * 100), indeterminate: false };
  }
  return { pct: 0, indeterminate: true };
}

/** The last two parts of a path (`session\block`), the confirm's main line. */
export function shortName(path) {
  const parts = String(path || '').split(/[\\/]/).filter(Boolean);
  return parts.slice(-2).join('\\') || String(path || '');
}

/** The confirm dialog's content for what the look found under `root`. */
export function confirmContent(found, root) {
  const folders = found?.folders || [];
  const leftAlone = found?.left_alone || [];
  const n = folders.length;
  const footer = leftAlone.length > 0
    ? `${STRINGS.RENDER.TIDY_TAKES_CONFIRM_FOOTER} ${STRINGS.RENDER.tidyTakesLeftAloneFooter(leftAlone.length)}`
    : STRINGS.RENDER.TIDY_TAKES_CONFIRM_FOOTER;
  return {
    title: STRINGS.RENDER.tidyTakesConfirmTitle(n),
    message: STRINGS.RENDER.tidyTakesConfirmMessage(n, root, found?.records_folder || ''),
    details: [
      ...folders.map((f) => ({ primary: shortName(f), secondary: f, title: f })),
      ...leftAlone.map((why) => ({ primary: STRINGS.RENDER.TIDY_TAKES_LEFT_ALONE, secondary: why, title: why })),
    ],
    footer,
    confirmLabel: STRINGS.RENDER.TIDY_TAKES_CONFIRM_BUTTON,
    destructive: true,
  };
}

/** The toast when the look found nothing to tidy: `{ message, level }`. */
export function noneFoundToast(found) {
  const leftAlone = found?.left_alone || [];
  return {
    message: STRINGS.RENDER.tidyTakesNoneFound(found?.folders_checked || 0, leftAlone.length, leftAlone[0] || ''),
    level: leftAlone.length > 0 ? 'warning' : 'info',
  };
}

/** The toast for a finished tidy: `{ message, level }`. Folders left alone
 *  on purpose (a planned batch's session) are a warning, not a failure. */
export function resultToast(result) {
  const removed = result?.removed || 0;
  const failed = result?.failed || [];
  const leftAlone = result?.left_alone || [];
  const done = STRINGS.RENDER.tidyTakesDone(removed, result?.sessions_removed || 0);
  if (failed.length === 0 && leftAlone.length === 0) return { message: done, level: 'success' };
  if (failed.length === 0) {
    return { message: `${done} ${STRINGS.RENDER.tidyTakesLeftAlone(leftAlone.length, leftAlone[0])}`, level: 'warning' };
  }
  return { message: STRINGS.RENDER.tidyTakesFailed(removed, failed.length, failed[0]), level: 'error' };
}

/**
 * The click flow. `pickFolder()` resolves to the picked folder or null,
 * `find(root)` / `tidy(root, folders)` are the IPC calls, `confirm` the
 * themed confirm, `toast(message, level, ms)`, `showProgress({ step, done,
 * total } | null)` paints the bar, `onBusyChange(busy)` greys the button,
 * and `listen` subscribes to the backend's `take_tidy_progress` events.
 */
export function createTakeTidy({ pickFolder, find, tidy, cancel, confirm, toast, showProgress, onBusyChange, onLookingChange, listen }) {
  let running = false;
  // The step whose events may paint the bar: a late "looking" event that
  // lands after the look answered must not repaint it under the confirm.
  let awaitedStep = null;

  listen?.('take_tidy_progress', (event) => {
    const { step, done, total } = event?.payload || {};
    if (running && step && step === awaitedStep) showProgress({ step, done, total });
  });

  function expectStep(step) {
    awaitedStep = step;
    onLookingChange?.(step === TIDY_STEP.LOOKING);
  }

  function setRunning(value) {
    running = value;
    onBusyChange?.(value);
  }

  async function lookAndTidy(root) {
    expectStep(TIDY_STEP.LOOKING);
    showProgress({ step: TIDY_STEP.LOOKING, done: 0, total: 0 });
    const found = await find(root);
    expectStep(null);
    showProgress(null);
    if (found?.cancelled) {
      toast(STRINGS.RENDER.TIDY_TAKES_LOOK_CANCELLED, 'info');
      return;
    }
    if (!found?.folders?.length) {
      const none = noneFoundToast(found);
      toast(none.message, none.level, 8000);
      return;
    }
    const content = confirmContent(found, root);
    if (!(await confirm(content.message, content))) return;
    expectStep(TIDY_STEP.TIDYING);
    showProgress({ step: TIDY_STEP.TIDYING, done: 0, total: found.folders.length });
    const result = await tidy(root, found.folders);
    const done = resultToast(result);
    toast(done.message, done.level, done.level === 'error' ? 10000 : undefined);
  }

  async function run() {
    if (running) return;
    setRunning(true);
    try {
      const root = await pickFolder();
      if (!root) return;
      await lookAndTidy(root);
    } catch (err) {
      toast(STRINGS.RENDER.tidyTakesRefused(err), 'error', 8000);
    } finally {
      expectStep(null);
      showProgress(null);
      setRunning(false);
    }
  }

  /** Stops a running look; it then answers as cancelled. */
  function cancelLook() {
    if (awaitedStep === TIDY_STEP.LOOKING) cancel?.();
  }

  return { run, cancelLook, isRunning: () => running };
}

/** Wires the Render tab's button, bar and line. `getCaptureLocations()` gives
 *  the Destinations folders: the picker starts in the first. */
export function startTakeTidy({ getCaptureLocations } = {}) {
  const button = document.querySelector('#tidy-take-folders-btn');
  const bar = document.querySelector('#take-tidy-progress');
  const line = document.querySelector('#take-tidy-status');
  const cancelButton = document.querySelector('#take-tidy-cancel-btn');
  const takeTidy = createTakeTidy({
    pickFolder: () => pickPath({
      field: 'render.tidy_take_folders',
      current: getCaptureLocations?.()?.[0] || '',
      directory: true,
      multiple: false,
      title: STRINGS.RENDER.TIDY_TAKES_PICK_TITLE,
    }),
    find: findJsonOnlyTakeFolders,
    tidy: tidyJsonOnlyTakeFolders,
    cancel: cancelTakeTidyLook,
    confirm: themedConfirm,
    toast: showToast,
    showProgress: (progress) => {
      if (!progress) {
        hideBar(bar);
        if (line) line.textContent = '';
        return;
      }
      showBar(bar, progressBar(progress.step, progress.done, progress.total));
      if (line) line.textContent = progressLine(progress.step, progress.done, progress.total);
    },
    onBusyChange: (busy) => { if (button) button.disabled = busy; },
    onLookingChange: (looking) => { if (cancelButton) cancelButton.hidden = !looking; },
    listen: tauriListen,
  });
  button?.addEventListener('click', () => takeTidy.run());
  cancelButton?.addEventListener('click', () => takeTidy.cancelLook());
  return takeTidy;
}
