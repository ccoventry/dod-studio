// report_problem.js — Help > Report a problem / Suggest something (#934).
//
// The user writes what happened, picks where, and ticks the logs to attach
// (ticked for them by where it happened, report_logic.js). Save writes one
// .zip with the Windows user name taken out (native::problem_report); then
// either GitHub's new-issue page opens with the text filled in and the user
// drags the zip in, or, with no GitHub account, Explorer shows the zip and
// the text is copied to send to whoever asked. Nothing is sent by the app,
// and it holds no keys or tokens.

import { save } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';
import { STRINGS } from './strings.js';
import { mbOrKbText } from './byte_size.js';
import { fileNameOf } from './path_display.js';
import { whileDialogOpens } from './dialog_wait.js';
import { showToast } from './toast.js';
import { reportFiles, reportVersions, saveProblemReport, revealInExplorer, logFrontendEvent } from './ipc_bridge.js';
import {
  visibleFiles, pretickedPaths, canSave, reportText, issueUrl, defaultReportName, defaultReportPath, tooBigForGitHub,
} from './report_logic.js';

const $ = (sel) => document.querySelector(sel);

function fileKindText(kind) {
  const R = STRINGS.REPORT;
  return { activity_log: R.KIND_ACTIVITY_LOG, hook_log: R.KIND_HOOK_LOG, crash_dump: R.KIND_CRASH_DUMP }[kind] || '';
}

function fileSizeText(file) {
  const size = mbOrKbText(file.size_bytes);
  return file.kept_bytes ? STRINGS.REPORT.fileSizeCut(size, mbOrKbText(file.kept_bytes)) : size;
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
 * `listFiles()`, `readVersions()`, `pickSavePath(defaultPath)`,
 * `saveZip({ reportText, paths, dest }, onProgress)`, `openIssue(url)`,
 * `revealFile(path)`, `copyText(text)`, `log(line)`, `now()`.
 */
export function createProblemReport(deps) {
  const R = STRINGS.REPORT;
  let files = [];
  let desktopDir = null;
  let versions = null;
  let ticked = new Set();
  let busy = false;
  let saved = null; // { path, text, url } of the last saved zip
  let loading = Promise.resolve(); // the open's read of the files and versions

  const kind = () => document.querySelector('input[name="report-kind"]:checked')?.value || 'problem';
  const where = () => document.querySelector('input[name="report-where"]:checked')?.value || 'studio';
  const description = () => $('#report-description')?.value || '';

  function drawFiles() {
    const list = $('#report-files');
    if (!list) return;
    list.replaceChildren();
    const shown = visibleFiles(files, kind());
    for (const file of shown) {
      list.appendChild(fileRow(file, ticked.has(file.path), (path, on) => {
        if (on) ticked.add(path); else ticked.delete(path);
      }, (path) => deps.revealFile(path)));
    }
    const none = $('#report-files-none');
    if (none) none.hidden = shown.length > 0;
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

  function setBusy(on) {
    busy = on;
    for (const el of document.querySelectorAll('#report-modal input, #report-modal textarea, .report-file-show')) el.disabled = on;
    drawSaveButton();
  }

  function showSaved(path, summary) {
    const panel = $('#report-saved');
    if (panel) panel.hidden = false;
    const name = fileNameOf(path);
    const savedText = $('#report-saved-text');
    if (savedText) savedText.textContent = R.saved(name, mbOrKbText(summary.zip_bytes));
    const big = $('#report-too-big');
    if (big) big.hidden = !tooBigForGitHub(summary.zip_bytes);
    const next = $('#report-next');
    if (next) next.textContent = '';
  }

  /** Writes the zip of what is picked now to `dest`, with progress, and
   *  shows the ways to send it. */
  async function writeZip(dest) {
    const picked = files.filter((f) => ticked.has(f.path) && visibleFiles([f], kind()).length);
    const details = { kind: kind(), where: where(), description: description(), versions };
    const text = reportText({ ...details, files: picked });
    const savedPanel = $('#report-saved');
    if (savedPanel) savedPanel.hidden = true;
    setProgress({ indeterminate: true, text: R.STATUS_STARTING });
    try {
      const summary = await deps.saveZip({ reportText: text, paths: picked.map((f) => f.path), dest }, onProgress);
      const progress = $('#report-progress');
      if (progress) progress.hidden = true;
      saved = { path: dest, text, url: issueUrl(details) };
      showSaved(dest, summary);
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

  function openGitHub() {
    if (!saved) return;
    deps.openIssue(saved.url);
    deps.log(R.githubLog);
    const next = $('#report-next');
    if (next) next.textContent = R.GITHUB_NEXT;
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
      if (next) next.textContent = R.COPY_FAILED;
    }
  }

  function resetForm() {
    const problem = document.querySelector('input[name="report-kind"][value="problem"]');
    if (problem) problem.checked = true;
    const studio = document.querySelector('input[name="report-where"][value="studio"]');
    if (studio) studio.checked = true;
    const text = $('#report-description');
    if (text) text.value = '';
    for (const id of ['#report-progress', '#report-saved']) {
      const el = $(id);
      if (el) el.hidden = true;
    }
    saved = null;
    files = [];
    versions = null;
    ticked = new Set();
    drawKind();
    drawFiles();
    drawVersions();
    drawSaveButton();
  }

  /** Opens the dialog fresh and reads the files and versions. While a save
   *  runs, only shows it again, so the save's end lands in the same form. */
  async function open() {
    const modal = $('#report-modal');
    if (!modal) return;
    modal.style.display = 'flex';
    if (busy) return;
    resetForm();
    deps.log(R.openedLog);
    $('#report-description')?.focus();
    loading = Promise.all([deps.listFiles(), deps.readVersions()]).then(([listing, read]) => {
      files = listing?.files || [];
      desktopDir = listing?.desktop_dir || null;
      versions = read;
      applyPreticks();
      drawVersions();
    });
    await loading;
  }

  function close() {
    const modal = $('#report-modal');
    if (modal) modal.style.display = 'none';
  }

  function wire() {
    for (const input of document.querySelectorAll('input[name="report-kind"], input[name="report-where"]')) {
      input.addEventListener('change', applyPreticks);
    }
    $('#report-description')?.addEventListener('input', drawSaveButton);
    $('#report-save-btn')?.addEventListener('click', saveReport);
    $('#report-close-btn')?.addEventListener('click', close);
    $('#report-github-btn')?.addEventListener('click', openGitHub);
    $('#report-other-way-btn')?.addEventListener('click', showFileAndCopy);
  }

  wire();
  return { open, close, saveReport };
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
    saveZip: saveProblemReport,
    openIssue: (url) => openUrl(url).catch((err) => console.error('Error opening the GitHub issue page:', err)),
    // revealInExplorer toasts its own failure.
    revealFile: (path) => revealInExplorer(path).catch(() => {}),
    copyText: (text) => navigator.clipboard.writeText(text),
    log: logFrontendEvent,
    now: () => new Date(),
  });
  $('#report-menu-btn')?.addEventListener('click', () => report.open());
  return report;
}
