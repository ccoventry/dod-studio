// vegas_script_install.js
// The Render tab's "Add Scripts to VEGAS…" button and the window it opens
// (#429, #1514, #2067): a row per VEGAS script Studio ships, each with a tick
// box and the state of its copy in VEGAS's script menu, and Install for the
// ticked ones. A copy older than this Studio's is shown as out of date and
// ticked, and a copy under an earlier name can be sent to the Recycle Bin
// with its own button, never by itself (#1928). At start-up the button gets
// a mark when a copy needs the user, and a script an update added that the
// user doesn't have is pointed out once (vegas_new_script_notice.js). Keyboard and focus follow the newer
// windows (queue_attention.js): Escape closes, focus starts on the first
// control that can take it, stays in the window after Install and Send to
// Recycle Bin, and goes back to the button on close. The rules are
// vegas_scripts_logic.js's;
// the copies, the reads and the activity-log lines are the backend's
// (`vegas_manager.rs`).

import { openUrl } from '@tauri-apps/plugin-opener';
import { vegasScriptsStatus, vegasInstallScripts, vegasRemoveOldCopy } from './ipc_bridge.js';
import { showToast } from './toast.js';
import { isDialogOpenBesides } from './themed_confirm.js';
import { createVegasNewScriptNotice } from './vegas_new_script_notice.js';
import { STRINGS } from './strings.js';
import {
  INSTALLED, defaultTicks, needsAttention, attentionCount, idsToInstall, selectAllState, toggleAll, scriptText,
} from './vegas_scripts_logic.js';

/** Each state's chip: its text and hover text keys in STRINGS.VEGAS_SCRIPTS. */
const STATE_KEYS = {
  [INSTALLED.CURRENT]: ['STATE_CURRENT', 'STATE_CURRENT_TITLE'],
  [INSTALLED.DIFFERENT]: ['STATE_DIFFERENT', 'STATE_DIFFERENT_TITLE'],
  [INSTALLED.MISSING]: ['STATE_MISSING', 'STATE_MISSING_TITLE'],
  [INSTALLED.IN_CLOUD]: ['STATE_IN_CLOUD', 'STATE_IN_CLOUD_TITLE'],
};

/**
 * Wires the button and its window, and checks the script menu once for the
 * button's mark and for new scripts to point out. Every IPC call, the toast,
 * the storage that remembers pointed-out scripts and the page are injectable
 * for tests;
 * failures of Install and Send to Recycle Bin are already toasted by the IPC
 * wrappers. Returns `{ open, checkForMark }`.
 */
export function startVegasScriptInstall({
  status = vegasScriptsStatus,
  install = vegasInstallScripts,
  removeOldCopy = vegasRemoveOldCopy,
  openHelp = openUrl,
  toast = showToast,
  storage = globalThis.localStorage,
  doc = document,
} = {}) {
  const S = STRINGS.VEGAS_SCRIPTS;
  const $ = (selector) => doc.querySelector(selector);
  const button = $('#vegas-script-install-btn');
  const mark = $('#vegas-script-install-mark');
  const markText = $('#vegas-script-install-mark-text');
  const modal = $('#vegas-scripts-modal');
  const folderEl = $('#vegas-scripts-folder');
  const allBox = $('#vegas-scripts-all');
  const listEl = $('#vegas-scripts-list');
  const statusEl = $('#vegas-scripts-status');
  const installBtn = $('#vegas-scripts-install-btn');
  const closeBtn = $('#vegas-scripts-close-btn');

  let scripts = [];
  let ticks = new Set();
  let busy = false;
  /** Each drawn row's tick box, by script id, for where focus goes. */
  let boxes = new Map();
  /** Ids to tick once the window lists them: the new-script notice's, kept
   *  while an Install or a Send to Recycle Bin runs or the menu is read. */
  const toTick = new Set();
  const notice = createVegasNewScriptNotice({ storage, toast, openWindow: (ids) => pointTo(ids) });

  const isOpen = () => !!modal && modal.style.display !== 'none';

  /** Focuses the first of `candidates` that is there and enabled. */
  function focusFirst(...candidates) {
    candidates.find((el) => el && !el.disabled)?.focus?.();
  }

  function setStatus(text) {
    if (statusEl) statusEl.textContent = text;
  }

  function markButton() {
    if (!mark) return;
    const n = attentionCount(scripts);
    mark.hidden = n === 0;
    mark.textContent = n === 0 ? '' : S.buttonMark(n);
    mark.title = n === 0 ? '' : S.buttonMarkTitle(n);
    // The button's aria-describedby reads this, so a keyboard or
    // screen-reader user hears what the mark means, not only on a hover.
    if (markText) markText.textContent = mark.title;
  }

  function stateChip(script) {
    const [textKey, titleKey] = STATE_KEYS[script.installed] ?? STATE_KEYS[INSTALLED.MISSING];
    const chip = doc.createElement('span');
    chip.className = 'vegas-scripts-state';
    chip.textContent = S[textKey];
    chip.title = S[titleKey];
    return chip;
  }

  function oldCopyLine(script, name) {
    const line = doc.createElement('div');
    line.className = 'vegas-scripts-old';
    const text = doc.createElement('span');
    text.textContent = S.oldCopy(name);
    text.title = S.OLD_COPY_TITLE;
    const remove = doc.createElement('button');
    remove.type = 'button';
    remove.className = 'danger-btn vegas-scripts-remove-old';
    remove.textContent = S.REMOVE_OLD_BUTTON;
    remove.title = S.REMOVE_OLD_TITLE;
    remove.disabled = busy;
    remove.addEventListener('click', () => removeOld(script.id, name));
    line.append(text, remove);
    return line;
  }

  function scriptRow(script) {
    const { title, description } = scriptText(script, S.SCRIPTS);
    const row = doc.createElement('li');
    row.className = `vegas-scripts-row state-${script.installed}`;
    row.classList.toggle('attention', needsAttention(script));
    row.dataset.scriptId = script.id;
    row.title = script.file_name;
    const pick = doc.createElement('label');
    pick.className = 'vegas-scripts-pick';
    const box = doc.createElement('input');
    box.type = 'checkbox';
    box.checked = ticks.has(script.id);
    box.disabled = busy;
    boxes.set(script.id, box);
    box.addEventListener('change', () => {
      if (box.checked) ticks.add(script.id);
      else ticks.delete(script.id);
      // Only the controls: redrawing the rows would take the focus off this box.
      renderControls();
    });
    const name = doc.createElement('span');
    name.className = 'vegas-scripts-name';
    name.textContent = title;
    pick.append(box, name);
    const about = doc.createElement('p');
    about.className = 'vegas-scripts-description';
    about.textContent = description;
    row.append(pick, stateChip(script), about, ...(script.old_copies || []).map((name) => oldCopyLine(script, name)));
    return row;
  }

  function render() {
    boxes = new Map();
    listEl?.replaceChildren(...scripts.map(scriptRow));
    renderControls();
  }

  /** Select all and Install, from the ticks. */
  function renderControls() {
    const all = selectAllState(scripts, ticks);
    if (allBox) {
      allBox.checked = all === 'all';
      allBox.indeterminate = all === 'some';
      allBox.disabled = busy || scripts.length === 0;
    }
    const n = idsToInstall(scripts, ticks).length;
    if (installBtn) {
      installBtn.textContent = S.installButton(n);
      installBtn.title = n === 0 ? S.INSTALL_NONE_TITLE : S.INSTALL_TITLE;
      installBtn.disabled = busy || n === 0;
    }
  }

  /** Reads the menu again; the rows and the button's mark follow. */
  async function readMenu() {
    const report = await status();
    scripts = report?.scripts || [];
    if (folderEl) folderEl.textContent = report?.folder ? S.folderLine(report.folder) : '';
    markButton();
  }

  /** Reads the menu again after a change, saying so in the window when it
   *  can't. */
  async function readMenuShowingFailure() {
    try {
      await readMenu();
      setStatus('');
    } catch (err) {
      setStatus(S.readFailed(err?.message ?? err));
    }
  }

  /** Ticks the ids waiting in `toTick` that the window lists; the rest
   *  wait for a read that lists them. */
  function tickWaiting() {
    const listed = new Set(scripts.map((s) => s.id));
    [...toTick].filter((id) => listed.has(id)).forEach((id) => {
      ticks.add(id);
      toTick.delete(id);
    });
  }

  /** Runs `work` with the window's controls off, then draws it again, with
   *  any ids the notice asked for meanwhile ticked. */
  async function whileBusy(work) {
    busy = true;
    render();
    try {
      await work();
    } finally {
      busy = false;
      tickWaiting();
      render();
    }
  }

  function show(shown) {
    if (modal) modal.style.display = shown ? 'flex' : 'none';
  }

  function close() {
    show(false);
    button?.focus?.();
  }

  /** Opens the window; `alsoTick` ids start ticked too (the new-script
   *  notice's, which defaultTicks leaves out once any script is installed). */
  async function open(alsoTick = []) {
    if (busy) return;
    alsoTick.forEach((id) => toTick.add(id));
    show(true);
    setStatus(S.READING);
    scripts = [];
    await whileBusy(async () => {
      try {
        await readMenu();
        ticks = defaultTicks(scripts);
        // Every script is listed now, so none is new any more.
        notice.rememberAll(scripts);
        setStatus('');
      } catch (err) {
        setStatus(S.readFailed(err?.message ?? err));
      }
    });
    // Install is off when nothing starts ticked (every copy current).
    focusFirst(installBtn, boxes.get(scripts[0]?.id), closeBtn);
  }

  /** The notice's Show scripts: opens the window with `ids` ticked. The
   *  toast sits above the window, so the window may be open already: then
   *  the ticks the user set stay and `ids` are added to them, at once, or
   *  once an Install or a Send to Recycle Bin that runs has ended. */
  async function pointTo(ids) {
    ids.forEach((id) => toTick.add(id));
    if (busy) {
      show(true);
      return;
    }
    if (!isOpen()) {
      await open();
      return;
    }
    tickWaiting();
    render();
  }

  async function installTicked() {
    const ids = idsToInstall(scripts, ticks);
    if (ids.length === 0 || busy) return;
    await whileBusy(async () => {
      setStatus(S.INSTALLING);
      try {
        const folder = await install(ids);
        toast(S.installDone(ids.length, folder), 'success');
        ids.forEach((id) => ticks.delete(id));
      } catch {
        // Toasted and logged where it was caught (ipc_bridge.js).
      }
      await readMenuShowingFailure();
    });
    // Install is off now when every ticked copy went in.
    focusFirst(installBtn, closeBtn);
  }

  async function removeOld(id, name) {
    if (busy) return;
    await whileBusy(async () => {
      setStatus(S.REMOVING);
      try {
        await removeOldCopy(name);
        toast(S.removeOldDone(name), 'success');
      } catch {
        // Toasted and logged where it was caught (ipc_bridge.js).
      }
      await readMenuShowingFailure();
    });
    // The redraw took away the button that had focus.
    focusFirst(boxes.get(id), installBtn, closeBtn);
  }

  /** The start-up check for the button's mark and the new-script notice.
   *  Quiet when the menu can't be read: the backend logs why, and the window
   *  says it when opened. */
  async function checkForMark() {
    try {
      await readMenu();
    } catch {
      // Logged by the backend (vegas_scripts_status); nothing to mark.
      return;
    }
    notice.pointOut(scripts);
  }

  button?.addEventListener('click', () => open());
  allBox?.addEventListener('change', () => {
    ticks = toggleAll(scripts, ticks);
    render();
  });
  installBtn?.addEventListener('click', () => installTicked());
  closeBtn?.addEventListener('click', () => close());
  // Esc is for the dialog on top.
  doc.addEventListener?.('keydown', (e) => {
    if (e.key === 'Escape' && isOpen() && !isDialogOpenBesides(modal, doc)) close();
  });
  $('#vegas-scripts-help-btn')?.addEventListener('click', () => {
    Promise.resolve(openHelp(S.HELP_URL)).catch((err) => console.error('Error opening the VEGAS scripts page:', err));
  });
  checkForMark();
  return { open, checkForMark };
}
