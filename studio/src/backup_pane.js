// backup_pane.js
// The Demo Auditor's Backups tab (#1331): which demos have a copy in a backup
// folder, and Back Up, which copies the ones that don't. Check Backups only
// compares; nothing is copied until Back Up is pressed, and nothing is ever
// moved, replaced or deleted (native::demo_backup). A copy counts once it was
// read back, so a row turns to Backed up only then.
//
// The two folder lists are saved with the settings (backup_folders.js). A
// change to either empties the table: what it said was about other folders.

import { listen } from '@tauri-apps/api/event';
import {
  cancelDemoBackup, copyDemoBackups, demoBackupFolders, revealInExplorer, scanDemoBackups,
} from './ipc_bridge.js';
import { setAuditorFooter } from './auditor_footer.js';
import { changeBackupFolders, getBackupFolders, onBackupFoldersLoaded } from './backup_folders.js';
import {
  afterCopy, backupTotals, copyProgressView, copyQuestion, copyResultLine, demoState, demosToCopy,
  listedDemos, roomLine, scanProgressView, targetFolder,
} from './backup_logic.js';
import { gbOrMbText } from './byte_size.js';
import { createFolderList } from './folder_list.js';
import { fileNameOf, folderOf, shownPath } from './path_display.js';
import { createClock, hideBar, showBar } from './progress_view.js';
import { STRINGS } from './strings.js';
import { themedConfirm } from './themed_confirm.js';
import { durationTextMs } from './time_format.js';

const S = STRINGS.BACKUPS;

/** Wires the tab. `onSettingsChange()` saves the app settings when a folder
 *  is added or removed. Returns `refresh()`, which asks the backup folders'
 *  drives again, for when the tab is opened. */
export function createBackupPane({ onSettingsChange = () => {} } = {}) {
  const $ = (id) => document.querySelector(`#backup-${id}`);
  const checkBtn = $('check-btn');
  const copyBtn = $('copy-btn');
  const cancelBtn = $('cancel-btn');
  const targetWrap = $('target-wrap');
  const targetSelect = $('target');
  const progress = $('progress');
  const status = $('status');
  const current = $('current');
  const body = $('body');
  if (!checkBtn || !body) return null;

  // The last check's demos and the backup folders it couldn't reach; `demos`
  // is null until a check has run on the folders as they are.
  let demos = null;
  let notConnected = [];
  let folderStates = [];
  let pickedTarget = '';
  let job = ''; // 'check' or 'copy' while one runs
  let view = null;
  const clock = createClock({ redraw: () => { if (view) draw(view); } });

  const stateOf = (folder) => folderStates.find((s) => s.path === folder);
  const target = () => targetFolder(folderStates, pickedTarget);

  const listText = (EMPTY) => ({ EMPTY, REMOVE: S.REMOVE, REMOVE_TITLE: S.REMOVE_TITLE });
  const demoList = createFolderList({
    listEl: $('demo-folder-list'),
    addBtn: $('add-demo-folder-btn'),
    field: 'auditor.backup_demos',
    dialogTitle: S.ADD_DEMO_FOLDER_DIALOG,
    text: listText(S.NO_DEMO_FOLDERS),
    getFolders: () => getBackupFolders().demoFolders,
    onChange: (demoFolders) => foldersChanged({ demoFolders }),
  });
  const backupList = createFolderList({
    listEl: $('folder-list'),
    addBtn: $('add-folder-btn'),
    field: 'auditor.backup_folder',
    dialogTitle: S.ADD_BACKUP_FOLDER_DIALOG,
    text: listText(S.NO_BACKUP_FOLDERS),
    getFolders: () => getBackupFolders().backupFolders,
    onChange: (backupFolders) => foldersChanged({ backupFolders }),
    noteFor: (folder) => {
      const state = stateOf(folder);
      if (!state) return null;
      if (!state.exists) return { text: S.NOT_CONNECTED, title: S.NOT_CONNECTED_TITLE, warn: true };
      return state.free_bytes === null ? null : { text: S.freeSpace(gbOrMbText(state.free_bytes)) };
    },
  });

  function foldersChanged(lists) {
    changeBackupFolders(lists);
    onSettingsChange();
    forgetCheck();
    askFolders();
  }

  function forgetCheck() {
    demos = null;
    notConnected = [];
    status.textContent = '';
    render();
  }

  /** Asks each backup folder's drive whether it is there and how full it is. */
  async function askFolders() {
    const { backupFolders } = getBackupFolders();
    try {
      folderStates = backupFolders.length ? (await demoBackupFolders(backupFolders)) ?? [] : [];
    } catch {
      folderStates = []; // logged by ipc_bridge; the check itself says what is wrong
    }
    renderControls();
  }

  function render() {
    renderTable();
    renderControls();
    const totals = backupTotals(demos ?? []);
    setAuditorFooter('backups', S.footer(totals));
  }

  function renderControls() {
    demoList.setLocked(!!job);
    backupList.setLocked(!!job);
    const { demoFolders, backupFolders } = getBackupFolders();
    const canCheck = demoFolders.length > 0 && backupFolders.length > 0;
    checkBtn.disabled = !!job || !canCheck;
    checkBtn.title = canCheck ? S.CHECK_TITLE : S.CHECK_NEEDS_FOLDERS;
    cancelBtn.disabled = !job;
    renderTarget();
    const missing = demosToCopy(demos ?? []).length;
    copyBtn.textContent = missing ? S.copyButton(missing) : S.COPY_BUTTON;
    copyBtn.title = whyNoCopy(missing);
    copyBtn.disabled = !!job || copyBtn.title !== '';
  }

  function whyNoCopy(missing) {
    if (!demos) return S.COPY_NEEDS_CHECK;
    if (!missing) return S.COPY_NOTHING;
    return target() ? '' : S.COPY_NO_FOLDER;
  }

  /** The choice of folder, shown only when there is one to make. */
  function renderTarget() {
    const connected = folderStates.filter((s) => s.exists);
    targetWrap.hidden = connected.length < 2;
    targetSelect.disabled = !!job;
    targetSelect.replaceChildren(...connected.map(({ path }) => new Option(path, path)));
    targetSelect.value = target()?.path ?? '';
  }

  function renderTable() {
    if (!demos?.length) {
      const td = document.createElement('td');
      td.colSpan = 4;
      td.className = 'table-empty';
      td.textContent = demos ? S.NO_DEMOS : S.TABLE_EMPTY;
      const tr = document.createElement('tr');
      tr.append(td);
      body.replaceChildren(tr);
      return;
    }
    body.replaceChildren(...listedDemos(demos).map(demoRow));
  }

  function demoRow(demo) {
    const state = demoState(demo);
    const name = document.createElement('td');
    const file = document.createElement('div');
    file.className = 'backup-demo-name';
    file.textContent = fileNameOf(demo.path);
    file.title = shownPath(demo.path);
    const folder = document.createElement('div');
    folder.className = 'backup-demo-folder';
    folder.textContent = shownPath(folderOf(demo.path));
    name.append(file, folder);

    const size = document.createElement('td');
    size.className = 'backup-size';
    size.textContent = gbOrMbText(demo.size_bytes);

    const stateCell = document.createElement('td');
    const chip = document.createElement('span');
    chip.className = `backup-state backup-state-${state}`;
    chip.textContent = S.STATE[state];
    chip.title = S.STATE_TITLE[state];
    stateCell.append(chip);

    const where = document.createElement('td');
    where.append(...demo.copies.map(copyLine));
    const note = demo.failed ? S.notCopied(demo.failed) : (demo.in_cloud && S.IN_CLOUD_NOTE);
    if (note) {
      const el = document.createElement('div');
      el.className = demo.failed ? 'backup-failed' : 'text-muted';
      el.textContent = note;
      where.append(el);
    }
    const tr = document.createElement('tr');
    tr.dataset.state = state;
    tr.append(name, size, stateCell, where);
    return tr;
  }

  /** A copy's path, which opens its folder. */
  function copyLine({ path }) {
    const shown = shownPath(path);
    const link = document.createElement('button');
    link.type = 'button';
    link.className = 'backup-copy-link';
    link.textContent = shown;
    link.addEventListener('click', () => revealInExplorer(shown).catch(() => {})); // revealInExplorer already toasts and logs the failure
    return link;
  }

  function draw(next) {
    // Cancel was pressed: the line says so until the job has ended.
    if (job && cancelBtn.disabled) return;
    view = next;
    showBar(progress, view);
    status.textContent = view.text + clock.suffix();
    current.textContent = view.current ?? '';
  }

  /** Runs `work` as the tab's one job, with its bar; resolves its answer and
   *  how long it took, or null once the status line says why it failed. */
  async function run(kind, firstView, work) {
    job = kind;
    renderControls();
    clock.start();
    draw(firstView);
    try {
      const answer = await work();
      return { answer, elapsed: durationTextMs(clock.ms()) };
    } catch (err) {
      status.textContent = String(err);
      return null;
    } finally {
      const text = status.textContent;
      job = '';
      view = null;
      clock.stop();
      hideBar(progress);
      current.textContent = '';
      status.textContent = text;
      await askFolders();
    }
  }

  listen('demo_backup_scan_progress', ({ payload }) => {
    if (job === 'check') draw({ ...scanProgressView(payload), current: shownPath(payload?.current) });
  }).catch(() => {}); // a progress listener that fails to attach only leaves the bar still
  listen('demo_backup_copy_progress', ({ payload }) => {
    if (job === 'copy') draw({ ...copyProgressView(payload), current: payload?.file ?? '' });
  }).catch(() => {}); // a progress listener that fails to attach only leaves the bar still

  /** The status line about the demos listed now. */
  function checkedLine() {
    return [
      S.checked(backupTotals(demos)),
      roomLine(demos, target()),
      notConnected.length ? S.notLookedIn(notConnected) : '',
    ].filter(Boolean).join(' ');
  }

  checkBtn.addEventListener('click', async () => {
    forgetCheck();
    const { demoFolders, backupFolders } = getBackupFolders();
    const done = await run('check', scanProgressView(null), () => scanDemoBackups(demoFolders, backupFolders));
    if (!done) return;
    if (done.answer.cancelled) {
      status.textContent = S.CHECK_CANCELLED;
      return;
    }
    demos = done.answer.demos;
    notConnected = [...done.answer.missing_folders, ...done.answer.missing_backups];
    render();
    status.textContent = checkedLine();
  });

  copyBtn.addEventListener('click', async () => {
    const to = target();
    const missing = demosToCopy(demos ?? []);
    if (!to || !missing.length) return;
    const unreachable = folderStates.filter((s) => !s.exists).map((s) => s.path);
    const question = copyQuestion(demos, unreachable);
    if (question && !(await themedConfirm(question, { title: S.TITLE, confirmLabel: S.CONFIRM_OK }))) return;
    demos = demos.map((d) => ({ ...d, failed: '' }));
    const done = await run('copy', copyProgressView(null), () => copyDemoBackups({
      demos: missing.map((d) => d.path), folders: getBackupFolders().demoFolders, backup: to.path,
    }));
    if (!done) return;
    demos = afterCopy(demos, done.answer);
    render();
    status.textContent = copyResultLine(done.answer, done.elapsed);
  });

  cancelBtn.addEventListener('click', async () => {
    cancelBtn.disabled = true;
    status.textContent = S.CANCELLING;
    try {
      await cancelDemoBackup();
    } catch {
      // ipc_bridge logged it; the job goes on and says so itself.
    }
  });

  targetSelect.addEventListener('change', () => {
    pickedTarget = targetSelect.value;
    if (demos) status.textContent = checkedLine();
  });

  onBackupFoldersLoaded(() => { forgetCheck(); askFolders(); });
  render();
  return { refresh: () => { if (!job) askFolders(); } };
}
