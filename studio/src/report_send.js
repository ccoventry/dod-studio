// report_send.js — Send to DoD Studio in Help > Report a problem (#2147).
//
// Send to DoD Studio… only gets the report ready: the dialog then says what
// would go, and the user can open the very files. Send now sends it, Don't
// send throws the copy away, and any change to the form does too. A report
// that doesn't arrive waits on this PC: it is listed here with Try now and
// Delete, and goes when Studio next starts. Nothing is sent without Send now
// or Try now having been pressed on that report.

import { STRINGS } from './strings.js';
import { mbOrKbText } from './byte_size.js';
import { showToast } from './toast.js';
import { canSave, sameReportForm } from './report_logic.js';
import {
  prepareReport, discardReadyReport, sendReadyReport, sendWaitingReport, waitingReports, deleteWaitingReport,
  sendWaitingReports, revealInExplorer, logFrontendEvent,
} from './ipc_bridge.js';
import {
  sendRequest, outcomeText, readyLines, leftOutText, waitingText, startMessages, shortId,
} from './report_send_logic.js';

const $ = (sel) => document.querySelector(sel);

/** How long a message about a report from an earlier session stays up. */
const START_TOAST_MS = 10000;

function show(sel, on) {
  const el = $(sel);
  if (el) el.hidden = !on;
}

function setText(sel, text) {
  const el = $(sel);
  if (el) el.textContent = text;
}

function drawList(sel, rows) {
  $(sel)?.replaceChildren(...rows);
}

function textRow(text) {
  const li = document.createElement('li');
  li.textContent = text;
  return li;
}

function rowButton(text, title, onClick) {
  const button = document.createElement('button');
  button.type = 'button';
  button.textContent = text;
  button.title = title;
  button.addEventListener('click', onClick);
  return button;
}

/**
 * The sending part of the dialog. `form` is the dialog's own
 * (report_problem.js): `isBusy()`, `setBusy(on)`, `snapshot()` (the form as
 * sameReportForm compares it), `loaded()` (resolves once the files and
 * versions have been read), `collect()` (resolves the report's text and
 * the ticked files that are still there), `setProgress({ pct, indeterminate,
 * text })`, `hideProgress()`, `reportGone(names)` (names ticked files that
 * went missing) and `settle(snapshot)` (the form now holds nothing that
 * hasn't gone).
 *
 * `deps` lets tests swap what it reaches: `prepare(request, onProgress)`,
 * `discard(id)`, `send(id, onProgress)`, `sendWaiting(id, onProgress)`,
 * `listWaiting()`, `deleteWaiting(id)`, `sendAllWaiting()`,
 * `revealFile(path)`, `copyText(text)`, `toast(text, kind, ms)`,
 * `log(line)`.
 */
export function createReportSending(form, deps) {
  const R = STRINGS.REPORT;
  let ready = null; // { report, form }: what Send now would send
  let waiting = []; // the reports that haven't arrived yet
  let kept = null; // { id, form }: this form's report, when it is one of them
  let sentId = null; // the ID the Copy button copies
  let startSending = false; // Studio's start is sending the waiting ones

  const isWaiting = () => !!kept && waiting.some((w) => w.id === kept.id) && sameReportForm(kept.form, form.snapshot());

  function drawSendButton() {
    const btn = $('#report-send-btn');
    if (!btn) return;
    const written = canSave(form.snapshot().description);
    btn.disabled = form.isBusy() || !written || !!ready || isWaiting();
    if (!written) btn.title = R.SAVE_TITLE_NEEDS_TEXT;
    else if (ready) btn.title = R.SEND_TITLE_READY;
    else btn.title = isWaiting() ? R.SEND_TITLE_WAITING : R.SEND_TITLE;
  }

  function drawReady() {
    show('#report-ready', !!ready);
    if (ready) {
      const { report, form: held } = ready;
      setText('#report-ready-text', R.ready(mbOrKbText(report.total_bytes)));
      drawList('#report-ready-files', readyLines(report, held.discordName).map(textRow));
      setText('#report-ready-left-out', leftOutText(report));
      show('#report-ready-left-out', !!report.left_out);
    }
    drawSendButton();
  }

  function drawWaiting() {
    show('#report-waiting', waiting.length > 0);
    drawList('#report-waiting-list', waiting.map((report) => {
      const li = document.createElement('li');
      const text = document.createElement('span');
      text.textContent = waitingText(report);
      li.append(
        text,
        rowButton(R.TRY_NOW, startSending ? R.START_SENDING_TITLE : R.TRY_NOW_TITLE, () => sendOne(report.id, deps.sendWaiting)),
        rowButton(R.DELETE_WAITING, startSending ? R.START_SENDING_TITLE : R.DELETE_WAITING_TITLE, () => removeWaiting(report.id)),
      );
      for (const button of li.querySelectorAll('button')) button.disabled = form.isBusy() || startSending;
      return li;
    }));
    drawSendButton();
  }

  async function readWaiting() {
    waiting = (await deps.listWaiting()) || [];
    drawWaiting();
  }

  function showResult(text, id) {
    sentId = id;
    setText('#report-send-result-text', text);
    show('#report-send-result', !!text);
    show('#report-copy-id-btn', !!id);
    if (text) $('#report-send-result')?.scrollIntoView?.({ block: 'nearest' });
  }

  /** Runs `work` with the dialog busy and its error shown. */
  async function whileBusy(work, failedText) {
    if (form.isBusy()) return;
    form.setBusy(true);
    try {
      await work();
    } catch (err) {
      form.setProgress({ pct: 0, text: failedText(err) });
      deps.toast(failedText(err), 'error');
    } finally {
      form.setBusy(false);
      drawReady();
      drawWaiting();
    }
  }

  /** Send to DoD Studio…: gets the report ready and shows what is in it. */
  function prepare() {
    if (ready || !canSave(form.snapshot().description)) return Promise.resolve();
    return whileBusy(async () => {
      showResult('', null);
      form.setProgress({ indeterminate: true, text: R.STATUS_READYING });
      // Send can be pressed before the logs are listed, which ticks them. The
      // inputs are off from here on.
      await form.loaded();
      const held = form.snapshot();
      const { missing, ...details } = await form.collect();
      const report = await deps.prepare(sendRequest(details), ({ done_bytes: done, total_bytes: total, file }) => {
        const pct = total > 0 ? Math.round((done / total) * 100) : 100;
        form.setProgress({ pct, text: R.statusAdding(file || '', pct) });
      });
      form.hideProgress();
      form.reportGone(missing);
      ready = { report, form: held };
      drawReady();
      $('#report-ready')?.scrollIntoView?.({ block: 'nearest' });
    }, R.readyFailed);
  }

  /** Throws the ready copy away. */
  function dropReady() {
    const { id } = ready.report;
    ready = null;
    drawReady();
    deps.discard(id).catch(() => {}); // the backend logged it; a leftover copy goes at a later start
  }

  function dontSend() {
    if (form.isBusy() || !ready) return;
    deps.log(R.dontSendLog(shortId(ready.report.id)));
    dropReady();
  }

  /** Sends the report `id` with `send` and shows what came of it. Resolves
   *  whether an answer came at all. */
  function sendOne(id, send) {
    return whileBusy(async () => {
      showResult('', null);
      form.setProgress({ indeterminate: true, text: R.STATUS_SENDING });
      const outcome = await sendOrKeep(id, send, ({ id: which, sent_bytes: sent, total_bytes: total }) => {
        if (which !== id) return; // one of the start's, which this waits for
        const pct = total > 0 ? Math.round((sent / total) * 100) : 100;
        // All of it is up: what is left is the answer.
        form.setProgress(pct < 100 ? { pct, text: R.statusSending(pct) } : { indeterminate: true, text: R.STATUS_WAITING_ANSWER });
      });
      form.hideProgress();
      const goneReport = formHolds(id) ? null : waiting.find((w) => w.id === id);
      showResult(outcomeText(id, outcome, goneReport), outcome.status === 'sent' ? shortId(id) : null);
      settleForm(id, outcome);
      await readWaiting();
    }, R.sendFailed);
  }

  /** `send`, but when it fails after the report was kept, the report is one
   *  of the waiting ones: Don't send would no longer stop it, Delete does. */
  async function sendOrKeep(id, send, onProgress) {
    try {
      return await send(id, onProgress);
    } catch (err) {
      await readWaiting();
      if (ready?.report.id === id && waiting.some((w) => w.id === id)) {
        kept = { id, form: ready.form };
        dropReady();
      }
      throw err;
    }
  }

  /** Whether the form still says what the report `id` does. */
  function formHolds(id) {
    if (ready?.report.id === id) return true;
    return kept?.id === id && sameReportForm(kept.form, form.snapshot());
  }

  /** Notes what an outcome means for the form: its report arrived, or it is
   *  one of the waiting ones. */
  function settleForm(id, outcome) {
    const held = [ready && { id: ready.report.id, form: ready.form }, kept].find((h) => h?.id === id);
    if (ready?.report.id === id) ready = null;
    if (!held) return;
    // A waiting report that was refused is removed: the form still has it.
    if (outcome.status === 'sent') form.settle(held.form);
    kept = outcome.status === 'not_yet' ? held : null;
  }

  function sendNow() {
    if (!ready) return Promise.resolve();
    return sendOne(ready.report.id, deps.send);
  }

  async function removeWaiting(id) {
    try {
      await deps.deleteWaiting(id);
    } catch (err) {
      deps.toast(R.deleteWaitingFailed(err), 'error');
    }
    await readWaiting();
  }

  async function copyId() {
    if (!sentId) return;
    try {
      await deps.copyText(sentId);
      deps.toast(R.idCopied(sentId), 'success');
    } catch (err) {
      deps.toast(R.idNotCopied(err), 'error');
    }
  }

  /** The form changed: what was ready is no longer what it says. */
  function formChanged() {
    if (ready && !sameReportForm(ready.form, form.snapshot())) dropReady();
    drawSendButton();
  }

  /** A cleared form: no result of the last one, nothing ready. */
  function reset() {
    showResult('', null);
    formChanged();
  }

  /** Studio's start: sends what waited and says what came of it. */
  async function sendOnStart() {
    startSending = true;
    try {
      const done = await deps.sendAllWaiting();
      for (const { text, kind } of startMessages(done || {})) deps.toast(text, kind, START_TOAST_MS);
    } catch {
      // The backend logged why; the reports stay in the list with Try now.
    }
    startSending = false;
    if (waiting.length) await readWaiting(); // the dialog was opened meanwhile
  }

  $('#report-send-btn')?.addEventListener('click', prepare);
  $('#report-send-now-btn')?.addEventListener('click', sendNow);
  $('#report-dont-send-btn')?.addEventListener('click', dontSend);
  $('#report-ready-open-btn')?.addEventListener('click', () => {
    if (!ready) return;
    deps.log(R.showedReadyLog);
    deps.revealFile(ready.report.zip_path);
  });
  $('#report-copy-id-btn')?.addEventListener('click', copyId);

  return { formChanged, reset, readWaiting, drawSendButton, sendOnStart, isWaiting };
}

/** The sending part with the real backend, and Studio's start sending what
 *  waited. Called once from report_problem.js. */
export function startReportSending(form) {
  const sending = createReportSending(form, {
    prepare: prepareReport,
    discard: discardReadyReport,
    send: sendReadyReport,
    sendWaiting: sendWaitingReport,
    listWaiting: waitingReports,
    deleteWaiting: deleteWaitingReport,
    sendAllWaiting: sendWaitingReports,
    revealFile: (path) => revealInExplorer(path).catch(() => {}), // revealInExplorer already toasts and logs the failure
    copyText: (text) => navigator.clipboard.writeText(text),
    toast: showToast,
    log: logFrontendEvent,
  });
  sending.sendOnStart();
  return sending;
}
