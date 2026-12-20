// crash_notice.js — asks the user to report a crash: when Studio starts, and
// when it comes back to the front (the game may have just closed), it looks
// for crashes since its last look (crash_notice_cmd.rs). With some waiting
// and the prompt on, a toast names the newest: Review opens Help > Report a
// problem filled in for it, Not now leaves it for the next look, and Don't
// ask again turns the prompt off. The report dialog's "After a crash" choice
// turns it on or off too. Nothing is sent: Review only opens the dialog.

import { STRINGS } from './strings.js';
import { showToast } from './toast.js';
import { crashNotices, dismissCrashNotice, setCrashPrompt, logFrontendEvent } from './ipc_bridge.js';
import { crashToastText, crashReportForm, newestCrash } from './crash_notice_logic.js';

/** Looks no more often than this when Studio keeps coming to the front. */
export const LOOK_EVERY_MS = 60000;

const PROMPT_INPUTS = 'input[name="report-crash-prompt"]';

/**
 * The prompt's state and toast. `deps`: `look()` resolves `{ prompt,
 * pending }` or null, `dismiss(id)`, `setPrompt(prompt)`, `openReport({
 * where, description })`, `toast(text, kind, ms, options)`, `log(line)`,
 * `now()` (a Date), `promptInputs()` (the dialog's "After a crash" radios).
 */
export function createCrashNotice(deps) {
  const R = STRINGS.REPORT;
  let lastLookMs = -Infinity;
  let asking = false; // a toast is up: a second look shows no second one

  function drawPrompt(prompt) {
    for (const input of deps.promptInputs()) input.checked = input.value === prompt;
  }

  function ask(pending) {
    const notice = newestCrash(pending);
    if (!notice || asking) return;
    asking = true;
    const done = () => { asking = false; };
    deps.toast(crashToastText(pending, deps.now()), 'warning', 0, {
      sticky: true,
      actions: [
        { label: R.CRASH_REVIEW, onClick: () => { done(); review(notice); } },
        { label: R.CRASH_NOT_NOW, onClick: () => { done(); deps.log(R.crashNotNowLog(notice.id)); } },
        { label: R.CRASH_NEVER, onClick: () => { done(); choose('off'); } },
      ],
    });
  }

  function review(notice) {
    deps.log(R.crashReviewLog(notice.id));
    deps.openReport(crashReportForm(notice, deps.now()));
    // Asked about once: Not now is the way to leave it for later.
    deps.dismiss(notice.id).catch(() => {}); // the backend logs a failed save, and the notice is only asked about again
  }

  function choose(prompt) {
    drawPrompt(prompt);
    return deps.setPrompt(prompt).catch((err) => {
      deps.toast(R.crashPromptFailed(err), 'error', 8000);
    });
  }

  /** Looks for crashes (at most every LOOK_EVERY_MS unless `force`) and asks
   *  about the newest when the prompt is on. */
  async function look({ force = false } = {}) {
    const nowMs = deps.now().getTime();
    if (!force && nowMs - lastLookMs < LOOK_EVERY_MS) return null;
    lastLookMs = nowMs;
    const found = await deps.look();
    if (!found) return null;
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
