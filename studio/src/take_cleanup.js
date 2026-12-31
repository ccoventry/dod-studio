// take_cleanup.js
//
// "After a clip is finished" (#644, the automatic half of Delete Take): keep a
// take, move it to the Recycle Bin, or delete it for good once its clip has
// rendered, and "Only when space is needed" to hold the permanent delete back
// until a capture or render batch is short of room.
//
// The backend does the work (take_cleanup_manager.rs) and decides which takes
// may go: only ones whose every render finished with the clip file still
// there. This module is the setting (its hint, the option that needs the
// permanent choice, and the confirm when that choice is turned on) and what
// the backend reports: a progress bar in the Render tab, then what went and
// what couldn't, as toasts.
//
// Everything above the page wiring is DOM-free so it can be unit tested
// (take_cleanup.test.js).
import { listen } from '@tauri-apps/api/event';
import { STRINGS } from './strings.js';
import { placesNow } from './place_names.js';
import { themedConfirm } from './themed_confirm.js';
import { showToast } from './toast.js';
import { renderSizeText } from './byte_size.js';
import { DELETE_TAKE_OWNER } from './take_delete.js';

export const AFTER_FINISH = { KEEP: 'keep', RECYCLE: 'recycle', DELETE: 'delete' };

/** The setting's value, with anything unknown read as Keep, as the backend does. */
export function normalizeChoice(value) {
  return Object.values(AFTER_FINISH).includes(value) ? value : AFTER_FINISH.KEEP;
}

/** "Only when space is needed" only means something with the permanent choice:
 *  the Recycle Bin frees no space until it is emptied. */
export function whenNeededAvailable(choice) {
  return choice === AFTER_FINISH.DELETE;
}

/** With "Only when space is needed" on, finished takes may cover a capture's
 *  shortfall, so the Highlights tab doesn't stop the batch up front: the backend
 *  makes room first and stops the batch itself when that can't help. */
export function makesRoomBeforeCapture(choice, whenNeeded) {
  return choice === AFTER_FINISH.DELETE && !!whenNeeded;
}

/** The line under the setting, saying what the current choice does. */
export function settingHint(choice, whenNeeded) {
  if (choice === AFTER_FINISH.RECYCLE) return STRINGS.TAKE_CLEANUP.HINT_RECYCLE;
  if (choice === AFTER_FINISH.DELETE) {
    return whenNeeded ? STRINGS.TAKE_CLEANUP.HINT_DELETE_WHEN_NEEDED : STRINGS.TAKE_CLEANUP.HINT_DELETE;
  }
  return STRINGS.TAKE_CLEANUP.HINT_KEEP;
}

/** Turning permanent deletion on asks first; leaving it on, or loading it, doesn't. */
export function needsConfirm(previous, next) {
  return next === AFTER_FINISH.DELETE && previous !== AFTER_FINISH.DELETE;
}

/**
 * Whether a `take_cleanup_done` payload reports anything: deleted, failed or
 * short. A held capture's room request can end with nothing to report about
 * once a second, only to take its progress bar down (#1684); that one needs no
 * free-space figure read again.
 */
export function cleanupReportedAnything(payload) {
  return (payload?.deleted?.length || 0) > 0 || (payload?.failed?.length || 0) > 0 || !!payload?.short;
}

/** The progress line for a `take_cleanup_progress` payload. */
export function progressText({ step, done, total } = {}) {
  return STRINGS.TAKE_CLEANUP.progressLine(step, done, total);
}

/**
 * The toasts for a `take_cleanup_done` payload, each `{ message, level }`:
 * what went, then what couldn't go or what the job is short of. A pass that
 * deleted some takes and failed on others says both. Empty when nothing went
 * and nothing needs saying.
 */
export function doneToasts(payload, formatSize) {
  const deleted = payload?.deleted || [];
  const failed = payload?.failed || [];
  const toasts = [];
  if (deleted.length > 0) {
    const total = deleted.reduce((sum, d) => sum + (Number(d.size_bytes) || 0), 0);
    toasts.push({
      message: STRINGS.TAKE_CLEANUP.doneToast(deleted.length, formatSize(total), payload.reason, payload.method),
      level: 'success',
    });
  }
  if (failed.length > 0) {
    toasts.push({ message: STRINGS.TAKE_CLEANUP.failedToast(failed.length, failed[0].error), level: 'error' });
  } else if (payload?.short) {
    toasts.push({
      message: STRINGS.TAKE_CLEANUP.shortToast(
        payload.reason,
        formatSize(payload.short.needed_bytes),
        formatSize(payload.short.available_bytes),
        Number(payload.short.moved_takes) || 0,
      ),
      level: 'warning',
    });
  }
  return toasts;
}

/**
 * The setting's controls, with every side effect injected.
 *
 * deps:
 *   confirm() -> Promise<boolean>   the permanent-deletion confirm
 *   render({ choice, whenNeeded, whenNeededEnabled, hint })  paints the controls
 *   onPicked()                      a choice was made, ahead of onChange(); not one whose confirm was cancelled
 *   onChange()                      persist the settings
 */
export function createTakeCleanupSetting({ confirm, render, onPicked, onChange }) {
  let choice = AFTER_FINISH.KEEP;
  let whenNeeded = false;

  function paint() {
    render({
      choice,
      whenNeeded,
      whenNeededEnabled: whenNeededAvailable(choice),
      hint: settingHint(choice, whenNeeded),
    });
  }

  return {
    /** Loads saved values without asking: they were confirmed when set. */
    set(nextChoice, nextWhenNeeded) {
      choice = normalizeChoice(nextChoice);
      whenNeeded = !!nextWhenNeeded;
      paint();
    },
    get() {
      return { choice, whenNeeded };
    },
    /** The select changed. A cancelled confirm puts the old choice back. */
    async choose(next) {
      const value = normalizeChoice(next);
      if (needsConfirm(choice, value) && !(await confirm())) {
        paint();
        return;
      }
      choice = value;
      paint();
      onPicked?.();
      onChange?.();
    },
    setWhenNeeded(value) {
      whenNeeded = !!value;
      paint();
      onChange?.();
    },
  };
}

/**
 * Subscribes to the backend's reports. `showProgress(progress | null)` paints
 * the bar; `toast(message, level)` shows each of the end's toasts
 * (`doneToasts`). `deleteTakeOwnsBar()` says a Delete Take the user started is
 * running: the bar is shared, and while it runs clean-up neither paints it nor
 * takes it down, so a held capture's room request can't hide the user's delete
 * (#1684).
 */
export function createTakeCleanupReports({
  listen: subscribe, showProgress, toast, formatSize, deleteTakeOwnsBar = () => false,
}) {
  subscribe('take_cleanup_progress', (event) => {
    const progress = event?.payload;
    if (progress?.step && !deleteTakeOwnsBar()) showProgress(progress);
  });
  subscribe('take_cleanup_done', (event) => {
    if (!deleteTakeOwnsBar()) showProgress(null);
    doneToasts(event?.payload, formatSize).forEach(({ message, level }) => toast(message, level));
  });
}

/**
 * Calls `onFreed()` after each clean-up report that deleted, failed or fell
 * short, for figures that read the drives again (the Capture tab's "Capture
 * Output Free"). An empty report, a held capture's room request that found
 * nothing to delete, reads nothing (#1684).
 */
export function onTakesFreedSpace(subscribe, onFreed) {
  subscribe('take_cleanup_done', (event) => {
    if (cleanupReportedAnything(event?.payload)) onFreed();
  });
}

// ── Page wiring ──────────────────────────────────────────────────────────────

let setting = null;
// Settings load before the page wiring runs (main.js's boot order), so a
// value loaded early waits here for initTakeCleanup.
let loaded = { choice: AFTER_FINISH.KEEP, whenNeeded: false };
/** A saved choice this build doesn't have (a newer Studio's), which runs as
 *  Keep and is saved back until the user picks one (#1580). */
let keptChoice = null;

function sizeText(bytes) {
  return renderSizeText(bytes, 2);
}

const drawnWatchers = []; // onTakeCleanupDrawn()'s

/** Calls `watcher` each time the setting is drawn: loaded, changed, or put back
 *  when the question about deleting was cancelled. */
export function onTakeCleanupDrawn(watcher) {
  drawnWatchers.push(watcher);
}

function renderSetting({ choice, whenNeeded, whenNeededEnabled, hint }) {
  const select = document.querySelector('#config-take-after-finish');
  const box = document.querySelector('#config-take-delete-when-needed');
  const hintEl = document.querySelector('#config-take-after-finish-hint');
  if (select) select.value = choice;
  if (box) {
    box.checked = whenNeeded;
    box.disabled = !whenNeededEnabled;
    const title = whenNeededEnabled ? STRINGS.TAKE_CLEANUP.WHEN_NEEDED_TITLE : STRINGS.TAKE_CLEANUP.WHEN_NEEDED_OFF_TITLE;
    box.title = title;
    const label = document.querySelector('label[for="config-take-delete-when-needed"]');
    if (label) label.title = title;
  }
  if (hintEl) hintEl.textContent = placesNow(hint);
  drawnWatchers.forEach((watcher) => watcher());
}

/** The Render tab's take-delete bar, shared with Delete Take: one delete at a
 *  time shows there, whoever started it. */
function showProgress(progress) {
  const wrap = document.querySelector('#render-take-delete-progress');
  if (!wrap) return;
  wrap.style.display = progress ? 'flex' : 'none';
  if (!progress) return;
  const pct = progress.total > 0 ? Math.round((progress.done / progress.total) * 100) : 0;
  const fill = wrap.querySelector('.progress-bar-fill');
  if (fill) fill.style.width = `${pct}%`;
  const label = wrap.querySelector('#render-take-delete-progress-label');
  if (label) label.textContent = progressText(progress);
}

/** What settings_sync.js saves. */
export function getTakeCleanupSetting() {
  const { choice, whenNeeded } = setting ? setting.get() : loaded;
  return { take_after_finish: keptChoice ?? choice, take_delete_only_when_space_needed: whenNeeded };
}

/** Whether the current setting makes room before a capture (capture_pane.js's launch guard). */
export function takeCleanupMakesRoom() {
  const { choice, whenNeeded } = setting ? setting.get() : loaded;
  return makesRoomBeforeCapture(choice, whenNeeded);
}

/** What settings_sync.js loads. */
export function setTakeCleanupSetting(choice, whenNeeded) {
  loaded = { choice: normalizeChoice(choice), whenNeeded: !!whenNeeded };
  keptChoice = typeof choice === 'string' && choice && choice !== loaded.choice ? choice : null;
  setting?.set(loaded.choice, loaded.whenNeeded);
}

/** `onSettingsChange` persists the settings when the user changes one. */
export function initTakeCleanup({ onSettingsChange } = {}) {
  setting = createTakeCleanupSetting({
    confirm: () => themedConfirm(STRINGS.TAKE_CLEANUP.CONFIRM_MESSAGE, {
      title: STRINGS.TAKE_CLEANUP.CONFIRM_TITLE,
      confirmLabel: STRINGS.TAKE_CLEANUP.CONFIRM_BUTTON,
    }),
    render: renderSetting,
    onPicked: () => { keptChoice = null; },
    onChange: onSettingsChange,
  });
  setting.set(loaded.choice, loaded.whenNeeded);

  document.querySelector('#config-take-after-finish')
    ?.addEventListener('change', (e) => setting.choose(e.target.value));
  document.querySelector('#config-take-delete-when-needed')
    ?.addEventListener('change', (e) => setting.setWhenNeeded(e.target.checked));

  createTakeCleanupReports({
    listen: (name, handler) => listen(name, handler)
      .catch((err) => console.error(`Failed to register ${name} listener (take cleanup):`, err)),
    showProgress,
    toast: (message, level) => showToast(message, level, level === 'success' ? 6000 : 10000),
    formatSize: sizeText,
    deleteTakeOwnsBar: () => document.querySelector('#render-take-delete-progress')?.dataset.owner === DELETE_TAKE_OWNER,
  });
}
