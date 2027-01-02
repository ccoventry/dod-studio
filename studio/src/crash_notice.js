// crash_notice.js — asks the user to report a crash: when Studio starts, and
// when it comes back to the front (the game may have just closed), it looks
// for crashes since its last look (crash_notice_cmd.rs). With some waiting
// and the prompt on, a toast names the newest: Review opens Help > Report a
// problem filled in for it, Not now (or closing the toast) leaves the crashes
// it asked about until Studio next starts, and Don't ask again turns the
// prompt off. The report dialog's "After a crash" choice
// turns it on or off too. Nothing is sent: Review only opens the dialog.

import { STRINGS } from './strings.js';
import { showToast } from './toast.js';
import { crashNotices, dismissCrashNotice, setCrashPrompt, logFrontendEvent } from './ipc_bridge.js';
import { crashToastText, crashReportForm, newestCrash } from './crash_notice_logic.js';

/** Looks no more often than this when Studio keeps coming to the front:
 *  short, since the look that matters is the one right after the game
 *  closes. */
export const LOOK_EVERY_MS = 10000;

const PROMPT_INPUTS = 'input[name="report-crash-prompt"]';

/**
 * The prompt's state and toast. `deps`: `look()` resolves `{ prompt,
 * pending }` or null, `dismiss(id)`, `setPrompt(prompt)`, `openReport({
 * where, description })` (resolves false when the dialog keeps another
 * report, which this crash is then not in), `toast(text, kind, ms, options)` (returns the
 * toast's element), `log(line)`, `now()` (a Date), `promptInputs()` (the
 * dialog's "After a crash" radios).
 *
 * The crashes a toast asked about, once it is answered or closed, are not
 * asked about again until Studio starts again (the backend forgets a
 * reviewed one for good). Choices are saved in the order they were made.
 * A look that was running when the user chose in the toast or the dialog
 * is not applied: it read the choice from before.
 */
export function createCrashNotice(deps) {
  const R = STRINGS.REPORT;
  let lastLookMs = -Infinity;
  let shown = null; // the toast on screen, until it is answered or closed
  let shownIds = []; // the crashes that toast asked about
  let prompt = 'ask';
  let choices = 0; // bumped by each choice, so an older look is dropped
  let saving = Promise.resolve(); // choices are saved one after another, in order
  const setAside = new Set(); // ids not to ask about again this session

  function drawPrompt(value) {
    prompt = value;
    for (const input of deps.promptInputs()) input.checked = input.value === value;
  }

  function ask(pending) {
    if (shown?.isConnected) return;
    // The toast went away, answered or closed with its x: what it asked
    // about waits until Studio next starts, like Not now.
    for (const id of shownIds) setAside.add(id);
    shownIds = [];
    const waiting = (pending || []).filter((n) => !setAside.has(n.id));
    const notice = newestCrash(waiting);
    if (!notice) return;
    shownIds = waiting.map((n) => n.id);
    shown = deps.toast(crashToastText(waiting, deps.now()), 'warning', 0, {
      sticky: true,
      actions: [
        { label: R.CRASH_REVIEW, onClick: () => review(notice) },
        { label: R.CRASH_NOT_NOW, onClick: () => { deps.log(R.crashNotNowLog(notice.id)); } },
        { label: R.CRASH_NEVER, onClick: () => { choose('off'); } },
      ],
    });
  }

  async function review(notice) {
    setAside.add(notice.id);
    deps.log(R.crashReviewLog(notice.id));
    const taken = await deps.openReport(crashReportForm(notice, deps.now()));
    // The dialog holds something else the user wrote: this crash isn't in it,
    // so it stays waiting.
    if (taken === false) {
      deps.log(R.crashNotTakenLog(notice.id));
      deps.toast(R.CRASH_NOT_TAKEN, 'info', 12000);
      return;
    }
    deps.dismiss(notice.id).catch(() => {}); // the backend logs a failed save, and the notice is only asked about again
  }

  function choose(value) {
    choices += 1;
    const before = prompt;
    drawPrompt(value);
    saving = saving.then(() => deps.setPrompt(value)).catch((err) => {
      drawPrompt(before);
      deps.toast(R.crashPromptFailed(err), 'error', 8000);
    });
    return saving;
  }

  /** Looks for crashes (at most every LOOK_EVERY_MS unless `force`) and asks
   *  about the newest when the prompt is on. */
  async function look({ force = false } = {}) {
    const nowMs = deps.now().getTime();
    // A last look in the future was before the clock was put back.
    if (!force && nowMs >= lastLookMs && nowMs - lastLookMs < LOOK_EVERY_MS) return null;
    lastLookMs = nowMs;
    const seen = choices;
    const found = await deps.look();
    if (!found || seen !== choices) return null;
    drawPrompt(found.prompt);
    if (found.prompt === 'ask') ask(found.pending);
    return found;
  }

  for (const input of deps.promptInputs()) {
    input.addEventListener('change', () => { if (input.checked) choose(input.value); });
  }

  return { look, choose };
}

/** Wires the crash prompt to the real backend and the report dialog
 *  (`report`, startProblemReport's). Called once from main.js. */
export function startCrashNotice(report) {
  const notice = createCrashNotice({
    look: crashNotices,
    dismiss: dismissCrashNotice,
    setPrompt: setCrashPrompt,
    openReport: (form) => report.openFor(form),
    toast: showToast,
    log: logFrontendEvent,
    now: () => new Date(),
    promptInputs: () => [...document.querySelectorAll(PROMPT_INPUTS)],
  });
  notice.look({ force: true });
  window.addEventListener('focus', () => { notice.look(); });
  return notice;
}
