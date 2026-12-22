// report_problem.js — Help > Report a problem / Suggest something (#934).
//
// The user writes what happened, picks where, and ticks the logs to attach
// (ticked for them by where it happened, report_logic.js). Save writes one
// .zip with the Windows user name taken out (native::problem_report); then
// either GitHub's new-issue page opens with the text filled in and the user
// drags the zip in, or, with no GitHub account, Explorer shows the zip and
// the text is copied to send to whoever asked. Nothing is sent by the app,
// and it holds no keys or tokens. After a crash, crash_notice.js opens it
// filled in (openFor).

import { save } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';
import { STRINGS } from './strings.js';
import { mbOrKbText } from './byte_size.js';
import { fileNameOf } from './path_display.js';
import { whileDialogOpens } from './dialog_wait.js';
import { showToast } from './toast.js';
import { reportFiles, reportCheckFiles, reportVersions, saveProblemReport, revealInExplorer, logFrontendEvent } from './ipc_bridge.js';
import {
  visibleFiles, pretickedPaths, canSave, reportText, issueUrl, defaultReportName, defaultReportPath, tooBigForGitHub, sameReportForm,
  fileDateText, GITHUB_ATTACHMENT_LIMIT_BYTES, REPORT_TEXT_NAME,
} from './report_logic.js';

const $ = (sel) => document.querySelector(sel);

function fileKindText(kind) {
  const R = STRINGS.REPORT;
  return { activity_log: R.KIND_ACTIVITY_LOG, hook_log: R.KIND_HOOK_LOG, crash_dump: R.KIND_CRASH_DUMP }[kind] || '';
}

function fileSizeText(file) {
  const R = STRINGS.REPORT;
  const size = mbOrKbText(file.size_bytes);
  if (file.kept_bytes) return R.fileSizeCut(size, mbOrKbText(file.kept_bytes));
  const date = file.kind === 'crash_dump' ? fileDateText(file.modified_unix_secs) : '';
  return date ? R.fileSizeDated(size, date) : size;
}

/** One file's row: its box, name, size, what it is, and Show. */
function fileRow(file, ticked, onToggle, onShow) {
  const li = document.createElement('li');
  li.className = 'report-file';
  const label = document.createElement('label');
  const box = document.createElement('input');
  box.type = 'checkbox';
  box.checked = ticked;
  box.dataset.path = file.path;
  box.addEventListener('change', () => onToggle(file.path, box.checked));
  const name = document.createElement('span');
  name.className = 'report-file-name';
  name.textContent = file.name;
  const size = document.createElement('span');
  size.className = 'report-file-size';
  size.textContent = fileSizeText(file);
  label.append(box, name, size);
  const show = document.createElement('button');
  show.type = 'button';
  show.className = 'report-file-show';
  show.textContent = STRINGS.REPORT.SHOW_FILE;
  show.title = STRINGS.REPORT.SHOW_FILE_TITLE;
  show.addEventListener('click', () => onShow(file.path));
  const what = document.createElement('div');
  what.className = 'report-file-what';
  what.textContent = fileKindText(file.kind);
  li.append(label, show, what);
  return li;
}

/**
 * The dialog's state and drawing. `deps` lets tests swap what it reaches:
 * `listFiles()`, `readVersions()`, `checkFiles(paths)`, `pickSavePath(defaultPath)`,
 * `saveZip({ reportText, paths, dest }, onProgress)`, `openIssue(url)` (rejects
 * when the page can't be opened), `revealFile(path)`, `copyText(text)`,
 * `log(line)`, `now()`.
 *
 * Closing the dialog keeps what was written, ticked and saved until Studio
 * closes: a user who closes it to look up the demo and the time comes back
 * to their text. A new save replaces the saved zip's send buttons. Once a
 * zip is saved, Start a new report clears the form for another one.
 */
function createProblemReport(deps) {
  const R = STRINGS.REPORT;
  let files = [];
  let desktopDir = null;
  let versions = null;
  let ticked = new Set();
  let busy = false;
  let readingFiles = false; // the open's read of the files is still running
  let saved = null; // { path, text, url, form } of the last saved zip
  let loading = Promise.resolve(); // the open's read of the files and versions

  const kind = () => document.querySelector('input[name="report-kind"]:checked')?.value || 'problem';
  const where = () => document.querySelector('input[name="report-where"]:checked')?.value || 'studio';
  const description = () => $('#report-description')?.value || '';
  const form = () => ({ description: description(), kind: kind(), where: where(), ticked: [...ticked] });

  function drawFiles() {
    const list = $('#report-files');
    if (!list) return;
    list.replaceChildren();
    const shown = visibleFiles(files, kind());
    for (const file of shown) {
      const row = fileRow(file, ticked.has(file.path), (path, on) => {
        if (on) ticked.add(path); else ticked.delete(path);
        drawNewButton();
      }, (path) => deps.revealFile(path));
      // A listing that lands during a save draws its rows off too: a tick
      // changed then would not be in the zip.
      for (const el of row.querySelectorAll('input, button')) el.disabled = busy;
      list.appendChild(row);
    }
    const status = $('#report-files-status');
    if (status) {
      status.textContent = readingFiles ? R.FILES_READING : R.FILES_NONE;
      status.hidden = !readingFiles && shown.length > 0;
    }
  }

  function drawVersions() {
    const list = $('#report-versions');
    if (!list) return;
    list.replaceChildren();
    const lines = versions
      ? [R.textStudio(versions.studio, versions.channel), R.textEngine(versions.engine), R.textHlae(versions.hlae), R.textWindows(versions.windows)]
      : [R.VERSIONS_READING];
    for (const line of lines) {
      const li = document.createElement('li');
      li.textContent = line;
      list.appendChild(li);
    }
  }

  function drawKind() {
    const isProblem = kind() === 'problem';
    const whereBox = $('#report-where');
    if (whereBox) whereBox.hidden = !isProblem;
    const text = $('#report-description');
    if (text) text.placeholder = isProblem ? R.DESCRIPTION_PLACEHOLDER_PROBLEM : R.DESCRIPTION_PLACEHOLDER_SUGGESTION;
  }

  function drawSaveButton() {
    const btn = $('#report-save-btn');
    if (!btn) return;
    const ready = canSave(description());
    btn.disabled = busy || !ready;
    btn.title = ready ? '' : R.SAVE_TITLE_NEEDS_TEXT;
  }

  /** Ticks the logs for the kind and where picked now, replacing any ticks
   *  made by hand: a new pick is a new answer to "what do we need". */
  function applyPreticks() {
    ticked = new Set(pretickedPaths(files, { kind: kind(), where: where() }));
    drawKind();
    drawFiles();
    drawNewButton();
  }

  function setProgress({ pct = 0, indeterminate = false, text = '' }) {
    const box = $('#report-progress');
    if (box) box.hidden = false;
    const bar = $('#report-progress .progress-bar-container');
    bar?.classList.toggle('indeterminate', indeterminate);
    const fill = $('#report-progress .progress-bar-fill');
    if (fill) fill.style.width = `${Math.max(0, Math.min(100, pct))}%`;
    const line = $('#report-progress-text');
    if (line) line.textContent = text;
  }

  function onProgress({ done_bytes: done, total_bytes: total, file }) {
    const pct = total > 0 ? Math.round((done / total) * 100) : 100;
    setProgress({ pct, text: R.statusAdding(file || '', pct) });
  }

  /** Start a new report shows only while the form is what the last zip
   *  holds, so it never clears text, a pick or a tick that is not in a zip
   *  yet (#1621 review). */
  function drawNewButton() {
    const btn = $('#report-new-btn');
    if (!btn) return;
    btn.hidden = !saved || !sameReportForm(saved.form, form());
    btn.disabled = busy;
  }

  function setBusy(on) {
    busy = on;
    for (const el of document.querySelectorAll('#report-modal input, #report-modal textarea, .report-file-show')) el.disabled = on;
    drawSaveButton();
    drawNewButton();
  }

  /** Shows the saved zip's line, what was left out, and the ways to send
   *  it. */
  function showSaved(path, summary, missing) {
    const panel = $('#report-saved');
    if (panel) panel.hidden = false;
    const name = fileNameOf(path);
    const savedText = $('#report-saved-text');
    if (savedText) savedText.textContent = R.saved(name, mbOrKbText(summary.zip_bytes));
    const gone = $('#report-files-gone');
    if (gone) {
      gone.textContent = missing.length ? R.filesGone(missing.join(', ')) : '';
      gone.hidden = !missing.length;
    }
    const big = $('#report-too-big');
    if (big) {
      big.textContent = R.tooBigForGitHub(mbOrKbText(GITHUB_ATTACHMENT_LIMIT_BYTES));
      big.hidden = !tooBigForGitHub(summary.zip_bytes);
    }
    const next = $('#report-next');
    if (next) next.textContent = '';
  }

  /** Writes the zip of what is ticked now to `dest`, with progress, and
   *  shows the ways to send it. The ticked files are checked again first,
   *  so the report lists exactly what goes in and names any that were gone
   *  (a new day, a newer dump) instead of dropping them without a word. */
  async function writeZip(dest) {
    const shown = files.filter((f) => ticked.has(f.path) && visibleFiles([f], kind()).length);
    const details = { kind: kind(), where: where(), description: description(), versions };
    // Built before the save so nothing after it can turn a saved zip into a
    // "could not be saved" (#934 review).
    const url = issueUrl(details);
    // The inputs are off while this runs, so this is what the zip holds.
    const savedForm = form();
    const savedPanel = $('#report-saved');
    if (savedPanel) savedPanel.hidden = true;
    setProgress({ indeterminate: true, text: R.STATUS_STARTING });
    try {
      const checked = await deps.checkFiles(shown.map((f) => f.path));
      const picked = checked?.files || [];
      const missing = checked?.missing || [];
      const text = reportText({ ...details, files: picked, missing });
      const summary = await deps.saveZip({ reportText: text, paths: picked.map((f) => f.path), dest }, onProgress);
      const progress = $('#report-progress');
      if (progress) progress.hidden = true;
      saved = { path: dest, text, url, form: savedForm };
      showSaved(dest, summary, missing);
      drawNewButton();
      if (missing.length) deps.log(R.filesGoneLog(missing.length));
    } catch (err) {
      setProgress({ pct: 0, text: R.saveFailed(err) });
      showToast(R.saveFailed(err), 'error');
    }
  }

  /** Save report…: busy from the click, so a second click while the save
   *  dialog is up does nothing. */
  async function saveReport() {
    if (busy || !canSave(description())) return;
    setBusy(true);
    try {
      // A quick Save right after opening still gets the Desktop and versions.
      await loading;
      const dest = await deps.pickSavePath(defaultReportPath(desktopDir, defaultReportName(deps.now())));
      if (dest) await writeZip(dest);
    } finally {
      setBusy(false);
    }
  }

  /** Opens GitHub's new-issue page and says what to do there, or, when it
   *  can't be opened, says so and points to the other way. */
  async function openGitHub() {
    if (!saved) return;
    const next = $('#report-next');
    try {
      await deps.openIssue(saved.url);
      deps.log(R.githubLog);
      if (next) next.textContent = R.GITHUB_NEXT;
    } catch (err) {
      deps.log(R.githubFailedLog(err));
      if (next) next.textContent = R.githubOpenFailed(err, R.OTHER_WAY_BUTTON);
    }
  }

  async function showFileAndCopy() {
    if (!saved) return;
    deps.revealFile(saved.path);
    deps.log(R.otherWayLog);
    const next = $('#report-next');
    try {
      await deps.copyText(saved.text);
      if (next) next.textContent = R.OTHER_WAY_NEXT;
    } catch {
      if (next) next.textContent = R.copyFailed(REPORT_TEXT_NAME);
    }
  }

  /** Takes a new listing: a file listed before keeps its tick, a new one
   *  is ticked when its kind is for what is picked now. */
  function takeListing(listed) {
    const known = new Set(files.map((f) => f.path));
    const pre = new Set(pretickedPaths(listed, { kind: kind(), where: where() }));
    ticked = new Set(listed.filter((f) => (known.has(f.path) ? ticked.has(f.path) : pre.has(f.path))).map((f) => f.path));
    files = listed;
  }

  /** Opens the dialog as it was left and reads the files and versions
   *  again (a log may have appeared since). While a save runs, only shows
   *  it again, so the save's end lands in the same form. */
  async function open() {
    const modal = $('#report-modal');
    if (!modal) return;
    modal.style.display = 'flex';
    if (busy) return;
    deps.log(R.openedLog);
    drawKind();
    drawVersions();
    drawSaveButton();
    drawNewButton();
    $('#report-description')?.focus();
    await readFilesAndVersions();
  }

  /** Opens the dialog as a problem report from `where`, starting with
   *  `description` when nothing is written yet (a crash's report,
   *  crash_notice.js). A text the user already wrote is kept as it is. */
  async function openFor({ where: place, description: text }) {
    const box = $('#report-description');
    if (!busy && box && !box.value.trim()) {
      for (const [name, value] of [['report-kind', 'problem'], ['report-where', place]]) {
        const input = document.querySelector(`input[name="${name}"][value="${value}"]`);
        if (input) input.checked = true;
      }
      box.value = text;
      applyPreticks();
    }
    await open();
  }

  /** Reads the files and versions again (a log or a dump may have appeared
   *  since the last read), showing that it is looking meanwhile. */
  function readFilesAndVersions() {
    readingFiles = true;
    drawFiles();
    loading = Promise.all([deps.listFiles(), deps.readVersions()]).then(([listing, read]) => {
      // A tick the listing changes (a newer dump, a new day's log) is not
      // the player's edit: a form that was the saved zip's stays so.
      const unedited = saved && sameReportForm(saved.form, form());
      takeListing(listing?.files || []);
      if (unedited) saved.form = { ...saved.form, ticked: [...ticked] };
      desktopDir = listing?.desktop_dir || null;
      versions = read;
    }).finally(() => {
      readingFiles = false;
      drawFiles();
      drawVersions();
      drawNewButton();
    });
    return loading;
  }

  /** Start a new report: the form as a first open leaves it (a problem in
   *  Studio, no text, the logs read again and ticked for that) and no saved
   *  zip, so a second report in a session does not start with the first
   *  one's text (#1621). The saved zip itself stays where it was saved. */
  async function startNew() {
    if (busy || !saved) return;
    saved = null;
    const text = $('#report-description');
    if (text) text.value = '';
    for (const [name, value] of [['report-kind', 'problem'], ['report-where', 'studio']]) {
      const input = document.querySelector(`input[name="${name}"][value="${value}"]`);
      if (input) input.checked = true;
    }
    for (const id of ['#report-saved', '#report-progress']) {
      const el = $(id);
      if (el) el.hidden = true;
    }
    // Ticked before the read, so a tick made while it runs stays: the
    // listing keeps the ticks of files it already had.
    applyPreticks();
    drawSaveButton();
    drawNewButton();
    deps.log(R.newReportLog);
    text?.focus();
    await readFilesAndVersions();
  }

  function close() {
    const modal = $('#report-modal');
    if (modal) modal.style.display = 'none';
  }

  function wire() {
    for (const input of document.querySelectorAll('input[name="report-kind"], input[name="report-where"]')) {
      input.addEventListener('change', applyPreticks);
    }
    $('#report-description')?.addEventListener('input', () => { drawSaveButton(); drawNewButton(); });
    $('#report-save-btn')?.addEventListener('click', saveReport);
    $('#report-close-btn')?.addEventListener('click', close);
    $('#report-new-btn')?.addEventListener('click', startNew);
    $('#report-github-btn')?.addEventListener('click', openGitHub);
    $('#report-other-way-btn')?.addEventListener('click', showFileAndCopy);
  }

  wire();
  return { open, openFor, close, saveReport, startNew };
}

/** Wires Help > Report a problem to the dialog with the real backend.
 *  Called once from main.js. */
export function startProblemReport() {
  const report = createProblemReport({
    listFiles: reportFiles,
    readVersions: reportVersions,
    pickSavePath: (defaultPath) => whileDialogOpens(() => save({
      title: STRINGS.REPORT.SAVE_DIALOG_TITLE,
      defaultPath,
      filters: [{ name: STRINGS.REPORT.ZIP_FILTER, extensions: ['zip'] }],
    })).catch((err) => {
      console.error('Save dialog failed:', err);
      return null;
    }),
    checkFiles: reportCheckFiles,
    saveZip: saveProblemReport,
    // A failure reaches openGitHub, which shows it in the dialog.
    openIssue: (url) => openUrl(url),
    revealFile: (path) => revealInExplorer(path).catch(() => {}), // revealInExplorer already toasts and logs the failure
    copyText: (text) => navigator.clipboard.writeText(text),
    log: logFrontendEvent,
    now: () => new Date(),
  });
  $('#report-menu-btn')?.addEventListener('click', () => report.open());
  return report;
}
