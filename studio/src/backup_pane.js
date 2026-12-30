// backup_pane.js
// The Demo Auditor's Backups tab (#1331): which demos have a copy in a backup
// folder, and Back Up, which copies the ones that don't. Check Backups only
// compares; nothing is copied until Back Up is pressed, and nothing is ever
// moved, replaced or deleted (native::demo_backup). A row says Backed up only
// once every byte of a copy was compared: as Studio makes one, or by Compare in
// Full for a file that only looks like a copy. That holds for the day of that
// read, which the row gives: a drive can spoil a file later and leave its size
// and date, which no check sees, only Read Backups Again.
//
// A job's result shows as soon as it is known: asking the backup folders' drives
// again can take a while when one is a network drive that is off, so nothing
// waits for that.
//
// The two folder lists are saved with the settings (backup_folders.js). A
// change to either empties the table: what it said was about other folders.

import { listen } from '@tauri-apps/api/event';
import {
  cancelDemoBackup, compareDemoBackups, copyDemoBackups, demoBackupFolders, revealInExplorer, scanDemoBackups,
} from './ipc_bridge.js';
import { setAuditorFooter } from './auditor_footer.js';
import { changeBackupFolders, getBackupFolders, onBackupFoldersLoaded } from './backup_folders.js';
import {
  afterCompareJob, afterCopy, backupTotals, compareProgressView, compareResultLine, copyNote, copyProgressView,
  copyQuestion, copyResultLine, countToReadAgain, demoState, demosToCompare, demosToCopy, demosToReadAgain, goneSince, lastReadOn, listedDemos, notCheckedLine, roomLine, scanProgressView, stateTitle, targetFolder, wentBadNote,
} from './backup_logic.js';
import { gbOrMbText } from './byte_size.js';
import { createFolderList } from './folder_list.js';
import { fileNameOf, folderOf, shownPath } from './path_display.js';
import { createClock, hideBar, showBar } from './progress_view.js';
import { STRINGS } from './strings.js';
import { themedConfirm } from './themed_confirm.js';
import { durationTextMs } from './time_format.js';
import { showToast } from './toast.js';

const S = STRINGS.BACKUPS;

// The copy job under way, settled when it ends.
let copying = null;

/** Whether demos are being copied now. */
export const isBackingUp = () => copying !== null;

/** Asks the running copy job to stop, and resolves when it has. */
export async function stopBackup() {
  if (!copying) return;
  await cancelDemoBackup().catch(() => {}); // logged by ipc_bridge
  await copying;
}

/** Wires the tab. `onSettingsChange()` saves the app settings when a folder
 *  is added or removed. Returns `refresh()`, which asks the backup folders'
 *  drives again, for when the tab is opened. */
export function createBackupPane({ onSettingsChange = () => {} } = {}) {
  const $ = (id) => document.querySelector(`#backup-${id}`);
  const checkBtn = $('check-btn');
  const copyBtn = $('copy-btn');
  const compareBtn = $('compare-btn');
  const againBtn = $('again-btn');
  const cancelBtn = $('cancel-btn');
  const targetWrap = $('target-wrap');
  const targetSelect = $('target');
  const sizeWrap = $('size-too-wrap');
  const sizeBox = $('size-too');
  const progress = $('progress');
  const status = $('status');
  const current = $('current');
  const body = $('body');
  if (!checkBtn || !body) return null;

  // The last check's answer (`native::demo_backup::Scan`), and its demos as
  // they are after the copies and compares since; null until a check has run on
  // the folders as they are.
  let scan = null;
  let demos = null;
  // Each backup folder's last answer, `{ state, question }`, by its path.
  const answers = new Map();
  let asked = 0; // counts askFolders' questions: an older answer is dropped
  let opened = false; // the drives are asked only once the tab is shown
  let pickedTarget = '';
  let job = ''; // 'check', 'compare', 'again' (a compare too) or 'copy' while one runs
  let cancelling = false;
  let aboutCheck = false; // the status line is checkedLine()'s
  let view = null;
  const clock = createClock({ redraw: () => { if (view) draw(view); } });

  const stateOf = (folder) => answers.get(folder)?.state;
  const folderStates = () => getBackupFolders().backupFolders.map(stateOf).filter(Boolean);
  const target = () => targetFolder(folderStates(), pickedTarget);
  const toCopy = () => demosToCopy(demos ?? [], sizeBox.checked);

  const listText = (EMPTY) => ({ EMPTY, REMOVE: S.REMOVE, REMOVE_TITLE: S.REMOVE_TITLE, removeLabel: S.removeLabel });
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
    scan = null;
    demos = null;
    say('');
    render();
  }

  /** Asks each backup folder's drive whether it is there and how full it is,
   *  each on its own, so a network drive that is off holds up no other. */
  function askFolders() {
    if (!opened) return;
    asked += 1;
    const question = asked;
    getBackupFolders().backupFolders.forEach((folder) => askFolder(folder, question));
  }

  async function askFolder(folder, question) {
    // Logged by ipc_bridge; the check itself says what is wrong.
    const [state] = (await demoBackupFolders([folder]).catch(() => null)) ?? [];
    if (!state || (answers.get(folder)?.question ?? 0) > question) return;
    answers.set(folder, { state, question });
    renderControls();
    if (aboutCheck) sayChecked();
  }

  /** Writes the status line, read out by a screen reader unless it is one of
   *  a job's many progress lines. */
  function say(text, { quiet = false } = {}) {
    aboutCheck = false;
    status.setAttribute('aria-live', quiet ? 'off' : 'polite');
    status.textContent = text;
  }

  /** The status line about the demos listed now. */
  function sayChecked() {
    const text = checkedLine();
    if (status.textContent !== text) say(text);
    aboutCheck = true;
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
    cancelBtn.disabled = !job || cancelling;
    renderTarget();
    const { sizeOnly } = backupTotals(demos ?? []);
    const looks = demosToCompare(demos ?? []).length;
    sizeWrap.hidden = sizeOnly === 0;
    sizeBox.disabled = !!job;
    compareBtn.hidden = looks === 0;
    compareBtn.disabled = !!job;
    compareBtn.textContent = S.compareButton(looks);
    const again = countToReadAgain(demos ?? []);
    againBtn.hidden = again === 0;
    againBtn.disabled = !!job;
    againBtn.textContent = S.againButton(again);
    const missing = toCopy().length;
    copyBtn.textContent = missing ? S.copyButton(missing) : S.COPY_BUTTON;
    copyBtn.title = whyNoCopy(missing);
    copyBtn.disabled = !!job || copyBtn.title !== '';
  }

  function whyNoCopy(missing) {
    if (!demos) return S.COPY_NEEDS_CHECK;
    if (!missing) return S.copyNothing(backupTotals(demos));
    if (target()) return '';
    return folderStates().length < getBackupFolders().backupFolders.length ? S.COPY_ASKING : S.COPY_NO_FOLDER;
  }

  /** The choice of folder, shown only when there is one to make. */
  function renderTarget() {
    const connected = folderStates().filter((s) => s.exists);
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
    const copied = new Set(toCopy());
    body.replaceChildren(...listedDemos(demos).map((demo) => demoRow(demo, copied.has(demo))));
  }

  function demoRow(demo, copied) {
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
    const stateText = document.createElement('span');
    stateText.className = `backup-state backup-state-${state}`;
    stateText.textContent = S.STATE[state];
    stateText.title = stateTitle(demo);
    stateCell.append(stateText);
    const asOf = lastReadOn(demo);
    if (asOf) {
      const day = document.createElement('div');
      day.className = 'backup-read-on';
      day.textContent = S.asOf(asOf);
      stateCell.append(day);
    }

    const where = document.createElement('td');
    where.append(...demo.copies.map((copy) => copyLine(demo, copy)));
    const note = (text, className) => {
      const el = document.createElement('div');
      el.className = className;
      el.textContent = text;
      where.append(el);
    };
    if (wentBadNote(demo)) note(wentBadNote(demo), 'backup-failed');
    (demo.no_backup ?? []).forEach(({ why }) => note(shownPath(why), 'backup-failed'));
    if (demo.failed) note(demo.failed, 'backup-failed');
    else if (copied && demo.in_cloud) note(S.IN_CLOUD_NOTE, 'text-muted');
    const tr = document.createElement('tr');
    tr.dataset.state = state;
    tr.append(name, size, stateCell, where);
    return tr;
  }

  /** A copy's path, which opens its folder, and how sure that copy is. */
  function copyLine(demo, copy) {
    const shown = shownPath(copy.path);
    const link = document.createElement('button');
    link.type = 'button';
    link.className = 'backup-copy-link';
    link.textContent = shown;
    link.addEventListener('click', () => revealInExplorer(shown).catch(() => {})); // revealInExplorer already toasts and logs the failure
    const text = copyNote(demo, copy);
    if (!text) return link;
    const note = document.createElement('span');
    note.className = 'text-muted';
    note.textContent = text;
    const line = document.createElement('div');
    line.append(link, note);
    return line;
  }

  function draw(next) {
    if (cancelling) return; // the line says so until the job has ended
    const first = !view;
    view = next;
    showBar(progress, view);
    say(view.text + clock.suffix(), { quiet: !first });
    current.textContent = view.current ?? '';
  }

  /** Runs `work` as the tab's one job, with its bar; resolves its answer and
   *  how long it took, or null once the status line says why it failed. */
  async function run(kind, firstView, work) {
    job = kind;
    renderControls();
    clock.start();
    draw(firstView);
    let failure = '';
    try {
      const answer = await work();
      return { answer, elapsed: durationTextMs(clock.ms()) };
    } catch (err) {
      failure = String(err);
      return null;
    } finally {
      job = '';
      cancelling = false;
      view = null;
      clock.stop();
      hideBar(progress);
      current.textContent = '';
      say(failure);
      renderControls();
      askFolders();
    }
  }

  listen('demo_backup_scan_progress', ({ payload }) => {
    // A compare ends with a check.
    if (job && job !== 'copy') draw({ ...scanProgressView(payload), current: shownPath(payload?.current) });
  }).catch(() => {}); // a progress listener that fails to attach only leaves the bar still
  listen('demo_backup_copy_progress', ({ payload }) => {
    if (job === 'copy') draw({ ...copyProgressView(payload), current: payload?.file ?? '' });
  }).catch(() => {}); // a progress listener that fails to attach only leaves the bar still

  listen('demo_backup_compare_progress', ({ payload }) => {
    if (job === 'compare' || job === 'again') draw({ ...compareProgressView(payload, job === 'again'), current: payload?.file ?? '' });
  }).catch(() => {}); // a progress listener that fails to attach only leaves the bar still

  /** The status line about a job that ended; what the check couldn't look at
   *  stands, since a copy of it was never looked for, and so does a backup
   *  folder on the demos' own drive. */
  const sayEnded = (line) => say([line, notCheckedLine(scan), sameDriveLine()].filter(Boolean).join(' '));

  const sameDriveLine = () => (scan.same_drive.length ? S.sameDrive(scan.same_drive) : '');

  function checkedLine() {
    const gone = goneSince(scan, folderStates());
    return [
      S.checked(backupTotals(demos)),
      roomLine(toCopy(), target()),
      notCheckedLine(scan),
      gone.length ? S.goneSince(gone) : '',
      sameDriveLine(),
    ].filter(Boolean).join(' ');
  }

  checkBtn.addEventListener('click', async () => {
    forgetCheck();
    const { demoFolders, backupFolders } = getBackupFolders();
    const done = await run('check', scanProgressView(null), () => scanDemoBackups(demoFolders, backupFolders));
    if (!done) return;
    if (done.answer.cancelled) {
      say(S.CHECK_CANCELLED);
      return;
    }
    scan = done.answer;
    demos = scan.demos;
    render();
    sayChecked();
  });

  copyBtn.addEventListener('click', async () => {
    const to = target();
    const wanted = toCopy();
    if (!to || !wanted.length) return;
    const question = copyQuestion(wanted, scan.missing_backups);
    if (question && !(await themedConfirm(question, { title: S.TITLE, confirmLabel: S.CONFIRM_OK }))) return;
    demos = demos.map((d) => ({ ...d, failed: '' }));
    const running = run('copy', copyProgressView(null), () => copyDemoBackups({
      demos: wanted.map((d) => d.path), folders: getBackupFolders().demoFolders, backup: to.path,
    }));
    copying = running;
    const done = await running;
    copying = null;
    if (done) demos = afterCopy(demos, done.answer);
    render();
    if (done) sayEnded(copyResultLine(done.answer, done.elapsed));
  });

  async function compare(wanted, again) {
    if (!wanted.length) return;
    demos = demos.map((d) => ({ ...d, failed: '' }));
    const { demoFolders, backupFolders } = getBackupFolders();
    const done = await run(again ? 'again' : 'compare', compareProgressView(null), () => compareDemoBackups({
      demos: wanted, folders: demoFolders, backups: backupFolders, again,
    }));
    if (done) {
      demos = afterCompareJob(demos, done.answer);
      scan = done.answer.checked ?? scan;
    }
    render();
    if (done) sayEnded(compareResultLine(done.answer, done.elapsed, again));
  }

  compareBtn.addEventListener('click', () => compare(demosToCompare(demos ?? []), false));
  againBtn.addEventListener('click', () => compare(demosToReadAgain(demos ?? []), true));

  cancelBtn.addEventListener('click', async () => {
    cancelling = true;
    renderControls();
    say(S.CANCELLING);
    // False: it came before the job had started, or as it ended.
    const stopping = await cancelDemoBackup().catch(() => false); // logged by ipc_bridge
    if (stopping !== false || !job) return;
    cancelling = false;
    renderControls();
    showToast(S.CANCEL_FAILED, 'error');
  });

  targetSelect.addEventListener('change', () => {
    pickedTarget = targetSelect.value;
    if (demos) sayChecked();
  });

  sizeBox.addEventListener('change', () => {
    render();
    if (demos) sayChecked();
  });

  onBackupFoldersLoaded(() => { forgetCheck(); askFolders(); });
  render();
  return {
    refresh: () => {
      opened = true;
      if (!job) askFolders();
    },
  };
}
