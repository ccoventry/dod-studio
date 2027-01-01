// report_problem.js — Help > Report a problem / Suggest something (#934).
//
// The user writes what happened, picks where, and ticks the logs to attach
// (ticked for them by where it happened, report_logic.js). Save writes one
// .zip with the Windows user name taken out (native::problem_report); then
// either GitHub's new-issue page opens with the text filled in and the user
// drags the zip in, or, with no GitHub account, Explorer shows the zip and
// the text is copied to send to whoever asked. Send to DoD Studio sends the
// same report from here instead (report_send.js, #2147). After a crash,
// crash_notice.js opens it filled in (openFor).

import { openUrl } from '@tauri-apps/plugin-opener';
import { STRINGS } from './strings.js';
import { mbOrKbText } from './byte_size.js';
import { fileNameOf } from './path_display.js';
import { pickSaveFile } from './pick_path.js';
import { showToast } from './toast.js';
import { createPlainWindow } from './plain_window.js';
import { reportFiles, reportCheckFiles, reportVersions, saveProblemReport, revealInExplorer, logFrontendEvent } from './ipc_bridge.js';
import { startReportSending } from './report_send.js';
import { neverFitsASentReport } from './report_send_logic.js';
import {
  crashIdFor, visibleFiles, pretickedPaths, canSave, reportText, issueUrl, defaultReportName, defaultReportPath, tooBigForGitHub, sameReportForm,
  fileDateText, GITHUB_ATTACHMENT_LIMIT_BYTES, REPORT_TEXT_NAME,
} from './report_logic.js';

const $ = (sel) => document.querySelector(sel);

/** What is off while a report is saved, got ready or sent. */
const BUSY_CONTROLS = '#report-modal input, #report-modal textarea, .report-file-show, #report-ready button, #report-waiting button';

function fileKindText(file) {
  const R = STRINGS.REPORT;
  const what = { activity_log: R.KIND_ACTIVITY_LOG, hook_log: R.KIND_HOOK_LOG, console_log: R.KIND_CONSOLE_LOG, crash_dump: R.KIND_CRASH_DUMP }[file.kind] || '';
  return neverFitsASentReport(file) ? `${what} ${R.KIND_TOO_LARGE_TO_SEND}` : what;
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
  what.textContent = fileKindText(file);
  li.append(label, show, what);
  return li;
}

/**
 * The dialog's state and drawing. `deps` lets tests swap what it reaches:
 * `listFiles()`, `readVersions()`, `checkFiles(paths)`, `pickSavePath(defaultPath)`,
 * `saveZip({ reportText, paths, dest }, onProgress)`, `openIssue(url)` (rejects
 * when the page can't be opened), `revealFile(path)`, `copyText(text)`,
 * `log(line)`, `now()`, and `startSending(form)`, which wires the sending part
 * to this form (report_send.js' createReportSending() says what it is given
 * and gives back).
 *
 * Closing the dialog keeps what was written, ticked and saved until Studio
 * closes: a user who closes it to look up the demo and the time comes back
 * to their text. A new save replaces the saved zip's send buttons. Once a
 * zip is saved or the report has been sent, Start a new report clears the
 * form for another one.
 */
function createProblemReport(deps) {
  const R = STRINGS.REPORT;
  const modal = $('#report-modal');
  const view = modal && createPlainWindow(modal, $('#report-close-btn'));
  let files = [];
  let desktopDir = null;
  let versions = null;
  let ticked = new Set();
  let busy = false;
  let readingFiles = false; // the open's read of the files is still running
  let saved = null; // { path, text, url, form } of the last saved zip
  let sentForm = null; // the form of the last report that arrived
  let crash = null; // { id, text, shown } the crash prompt opened the dialog with; `shown`: its text with an earlier crash's above it
  let loading = Promise.resolve(); // the open's read of the files and versions

  const kind = () => document.querySelector('input[name="report-kind"]:checked')?.value || 'problem';
  const where = () => document.querySelector('input[name="report-where"]:checked')?.value || 'studio';
  const description = () => $('#report-description')?.value || '';
  const discordName = () => ($('#report-discord')?.value || '').trim();
  const form = () => ({ description: description(), kind: kind(), where: where(), ticked: [...ticked], discordName: discordName() });

  function drawFiles() {
    const list = $('#report-files');
    if (!list) return;
    list.replaceChildren();
    const shown = visibleFiles(files, kind());
    for (const file of shown) {
      const row = fileRow(file, ticked.has(file.path), (path, on) => {
        if (on) ticked.add(path); else ticked.delete(path);
        formChanged();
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
    formChanged();
  }

  function hideProgress() {
    const box = $('#report-progress');
    if (box) box.hidden = true;
  }

  function setProgress({ pct = 0, indeterminate = false, text = '' }) {
    const box = $('#report-progress');
    if (box?.hidden) {
      box.hidden = false;
      // The buttons stay in view while the bar's place may be scrolled away.
      box.scrollIntoView?.({ block: 'nearest' });
    }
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

  /** Start a new report shows only while the form is what the last zip or
   *  the last sent report holds, so it never clears text, a pick or a tick
   *  that is in neither yet (#1621 review). */
  function drawNewButton() {
    const btn = $('#report-new-btn');
    if (!btn) return;
    btn.hidden = !isSettled();
    btn.disabled = busy;
  }

  /** Whether the form is what the last zip or the last sent report holds. */
  function isSettled() {
    return [saved?.form, sentForm].some((held) => sameReportForm(held, form()));
  }

  /** After any change to the form. */
  function formChanged() {
    drawSaveButton();
    drawNewButton();
    sending.formChanged();
  }

  function setBusy(on) {
    busy = on;
    for (const el of document.querySelectorAll(BUSY_CONTROLS)) el.disabled = on;
    drawSaveButton();
    drawNewButton();
    sending.drawSendButton();
  }

  /** Names the ticked files that were gone, or hides the line. */
  function showGone(missing) {
    const gone = $('#report-files-gone');
    if (!gone) return;
    gone.textContent = missing.length ? R.filesGone(missing.join(', ')) : '';
    gone.hidden = !missing.length;
    if (missing.length) deps.log(R.filesGoneLog(missing.length));
  }

  /** Shows the saved zip's line and the ways to send it. */
  function showSaved(path, summary) {
    const panel = $('#report-saved');
    if (panel) panel.hidden = false;
    const name = fileNameOf(path);
    const savedText = $('#report-saved-text');
    if (savedText) savedText.textContent = R.saved(name, mbOrKbText(summary.zip_bytes));
    const big = $('#report-too-big');
    if (big) {
      big.textContent = R.tooBigForGitHub(mbOrKbText(GITHUB_ATTACHMENT_LIMIT_BYTES));
      big.hidden = !tooBigForGitHub(summary.zip_bytes);
    }
    const next = $('#report-next');
    if (next) next.textContent = '';
  }

  /** The report as the form has it now: its text and the paths of the ticked
   *  files, checked again first, so the report lists exactly what goes in
   *  and names any that were gone (a new day, a newer dump) instead of
   *  dropping them without a word. `withDiscordName`: only for a report that
   *  is sent to DoD Studio. */
  async function collect({ withDiscordName }) {
    const shown = files.filter((f) => ticked.has(f.path) && visibleFiles([f], kind()).length);
    const details = { kind: kind(), where: where(), versions };
    const written = { ...details, description: description(), discordName: withDiscordName ? discordName() : '' };
    const checked = await deps.checkFiles(shown.map((f) => f.path));
    const picked = checked?.files || [];
    const missing = checked?.missing || [];
    const crashId = crashIdFor(crash, description());
    return { ...details, crashId, reportText: reportText({ ...written, files: picked, missing }), paths: picked.map((f) => f.path), missing };
  }

  /** Writes the zip of what is ticked now to `dest`, with progress, and
   *  shows the ways to send it. */
  async function writeZip(dest) {
    // Built before the save so nothing after it can turn a saved zip into a
    // "could not be saved" (#934 review).
    const url = issueUrl({ kind: kind(), where: where(), description: description(), versions });
    // The inputs are off while this runs, so this is what the zip holds.
    const savedForm = form();
    const savedPanel = $('#report-saved');
    if (savedPanel) savedPanel.hidden = true;
    showGone([]);
    setProgress({ indeterminate: true, text: R.STATUS_STARTING });
    try {
      const { reportText: text, paths, missing } = await collect({ withDiscordName: false });
      const summary = await deps.saveZip({ reportText: text, paths, dest }, onProgress);
      hideProgress();
      saved = { path: dest, text, url, form: savedForm };
      showSaved(dest, summary);
      showGone(missing);
      drawNewButton();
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
    if (!view) return;
    view.open(busy ? null : $('#report-description'));
    if (busy) return;
    deps.log(R.openedLog);
    drawKind();
    drawVersions();
    drawSaveButton();
    drawNewButton();
    sending.drawSendButton();
    await Promise.all([readFilesAndVersions(), sending.readWaiting()]);
  }

  /** Whether the form holds nothing that would be lost: no text, a text
   *  Studio itself put there for an earlier crash, or a report that was saved
   *  or sent as it stands. */
  function formIsFree() {
    const text = description();
    return !text.trim() || text === crash?.shown || isSettled();
  }

  /** Opens the dialog as a problem report from `where`, starting with
   *  `description` (a crash's report, crash_notice.js, whose `crashId` it is
   *  about). An earlier crash's text, looked at and not saved or sent, stays
   *  above it. A text the user wrote and hasn't saved or sent is kept as it is:
   *  then, and while a report is being saved or sent, this resolves false. */
  async function openFor({ where: place, description: text, crashId = null }) {
    const box = $('#report-description');
    const taken = !busy && !!box && formIsFree();
    if (taken) {
      if (isSettled()) clearForm();
      for (const [name, value] of [['report-kind', 'problem'], ['report-where', place]]) {
        const input = document.querySelector(`input[name="${name}"][value="${value}"]`);
        if (input) input.checked = true;
      }
      box.value = [description().trim(), text].filter(Boolean).join('\n\n');
      crash = { id: crashId, text, shown: box.value };
      applyPreticks();
    }
    await open();
    return taken;
  }

  /** Reads the files and versions again (a log or a dump may have appeared
   *  since the last read), showing that it is looking meanwhile. */
  function readFilesAndVersions() {
    readingFiles = true;
    drawFiles();
    loading = Promise.all([deps.listFiles(), deps.readVersions()]).then(([listing, read]) => {
      // A tick the listing changes (a newer dump, a new day's log) is not
      // the player's edit: a form that was the saved zip's, or the sent
      // report's, stays so.
      const [savedSame, sentSame] = [saved?.form, sentForm].map((held) => sameReportForm(held, form()));
      takeListing(listing?.files || []);
      if (savedSame) saved.form = { ...saved.form, ticked: [...ticked] };
      if (sentSame) sentForm = { ...sentForm, ticked: [...ticked] };
      desktopDir = listing?.desktop_dir || null;
      versions = read;
    }).finally(() => {
      readingFiles = false;
      drawFiles();
      drawVersions();
      formChanged();
    });
    return loading;
  }

  /** Start a new report: the form as a first open leaves it (a problem in
   *  Studio, no text or Discord name, the logs read again and ticked for
   *  that) and no saved zip, so a second report in a session does not start
   *  with the first one's text (#1621). The saved zip itself stays where it
   *  was saved. */
  async function startNew() {
    if (busy || !(saved || sentForm)) return;
    clearForm();
    deps.log(R.newReportLog);
    $('#report-description')?.focus();
    await readFilesAndVersions();
  }

  /** The form as a first open leaves it, without the last report. */
  function clearForm() {
    saved = null;
    sentForm = null;
    for (const box of [$('#report-description'), $('#report-discord')]) if (box) box.value = '';
    for (const [name, value] of [['report-kind', 'problem'], ['report-where', 'studio']]) {
      const input = document.querySelector(`input[name="${name}"][value="${value}"]`);
      if (input) input.checked = true;
    }
    for (const id of ['#report-saved', '#report-progress', '#report-files-gone']) {
      const el = $(id);
      if (el) el.hidden = true;
    }
    // Ticked before the read, so a tick made while it runs stays: the
    // listing keeps the ticks of files it already had.
    applyPreticks();
    sending.reset();
  }

  function wire() {
    for (const input of document.querySelectorAll('input[name="report-kind"], input[name="report-where"]')) {
      input.addEventListener('change', applyPreticks);
    }
    for (const id of ['#report-description', '#report-discord']) $(id)?.addEventListener('input', formChanged);
    $('#report-save-btn')?.addEventListener('click', saveReport);
    $('#report-new-btn')?.addEventListener('click', startNew);
    $('#report-github-btn')?.addEventListener('click', openGitHub);
    $('#report-other-way-btn')?.addEventListener('click', showFileAndCopy);
  }

  const sending = deps.startSending({
    isBusy: () => busy,
    setBusy,
    snapshot: form,
    loaded: () => loading,
    collect: () => collect({ withDiscordName: true }),
    setProgress,
    hideProgress,
    reportGone: showGone,
    settle: (held) => { sentForm = held; },
  });
  wire();
  return { open, openFor, close: () => view?.close(), saveReport, startNew };
}

/** Wires Help > Report a problem to the dialog with the real backend.
 *  Called once from main.js. */
export function startProblemReport() {
  const report = createProblemReport({
    listFiles: reportFiles,
    readVersions: reportVersions,
    pickSavePath: (defaultPath) => pickSaveFile({
      title: STRINGS.REPORT.SAVE_DIALOG_TITLE,
      defaultPath,
      filters: [{ name: STRINGS.REPORT.ZIP_FILTER, extensions: ['zip'] }],
    }).catch((err) => {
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
    startSending: startReportSending,
  });
  $('#report-menu-btn')?.addEventListener('click', () => report.open());
  return report;
}
