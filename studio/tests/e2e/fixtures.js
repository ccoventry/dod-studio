// Shared Playwright `test` for every spec. It fails a test when the page throws
// an uncaught error or leaves a promise rejection unhandled (both arrive as
// `pageerror`), so a pane that crashes on boot can no longer pass quietly
// against the IPC mock's `undefined` answers.
//
// Import `test` and `expect` from here, never from '@playwright/test'.
import { test as base, expect } from '@playwright/test';
import { trackRequests } from './boot_requests.js';
import { retryRefusedLoads } from './refused_loads.js';

// The e2e server sends the real app shell with Studio's content security
// policy (vite.config.e2e.js, #2157), so a spec that boots index.html fails on
// anything the built app's window would refuse: an inline script or event
// handler, an image or request from a source the policy leaves out.
// `npm run tauri dev` loads the dev server directly and applies no policy, so
// these specs are where a refusal shows before a release build.

/** True for a console line in which the browser refused something under the page's policy. */
function isCspRefusal(text) {
  return /Content Security Policy/.test(text);
}

// Errors a test may leave behind. Each entry says why; keep this list short and
// fix the cause instead of adding to it. `pattern` is matched against the
// error's message.
export const ALLOWED_PAGE_ERRORS = [];

export function isAllowedPageError(message, allowed = ALLOWED_PAGE_ERRORS) {
  return allowed.some((entry) => entry.pattern.test(message));
}

export const test = base.extend({
  // Watches the page's requests from before `goto`: for waitForBoot's failure
  // message, to load a page again when a script's connection was refused, and to
  // say on a failed test which requests failed or got no answer (a harness that
  // never got ready says nothing itself, #2139).
  requestTracker: [
    async ({ page }, use, testInfo) => {
      const tracker = trackRequests(page);
      retryRefusedLoads(page, (urls) => {
        const description = `loaded the page again, connection refused for: ${urls.join(', ')}`;
        console.warn(description);
        testInfo.annotations.push({ type: 'load-retried', description });
      });
      await use(null);
      if (testInfo.status === testInfo.expectedStatus) return;
      const lines = requestLines(tracker);
      if (lines.length) console.warn(`"${testInfo.title}" failed; ${lines.join('; ')}`);
    },
    { auto: true },
  ],
  cspRefusals: [
    async ({ page }, use) => {
      const refusals = [];
      page.on('console', (msg) => {
        if (isCspRefusal(msg.text())) refusals.push(msg.text());
      });
      await use(refusals);
      expect(refusals, "the app shell used something Studio's content security policy refuses").toEqual([]);
    },
    { auto: true },
  ],
  pageErrors: [
    async ({ page }, use) => {
      const errors = [];
      page.on('pageerror', (err) => {
        const message = `${err.name}: ${err.message}`;
        if (!isAllowedPageError(message)) errors.push(`${message}\n${err.stack ?? ''}`.trim());
      });
      await use(errors);
      expect(errors, 'the page threw or left a promise rejection unhandled').toEqual([]);
    },
    { auto: true },
  ],
});

// How long `waitForBoot` waits in all: the page's own boot watchdog deadline
// (`public/boot_watchdog.js`, 20 s; `src/e2e_tooling_pins.test.js` keeps the two
// equal). It was 15 s, under the page's own limit, and the grouped-half test
// missed it once on CI (dev push of #1655).
const BOOT_TIMEOUT_MS = 20000;
// A boot still waiting after this long is reloaded once (see waitForBoot).
// Local boots take 0.3 to 3 s.
const BOOT_RETRY_MS = 8000;
// How many unanswered or failed requests a failure message names.
const MAX_LISTED_REQUESTS = 5;

/** The failure text of a boot that did not finish: the page's state and the scripts it had loaded. */
export function bootFailureMessage(state, scripts) {
  return `main.js's boot did not finish within the wait: boot state '${state}', ${scripts} of the page's scripts loaded`;
}

/** The lines naming the requests a stalled boot was waiting on, or that failed. */
function requestLines(tracker) {
  const lines = [];
  const unanswered = tracker.unanswered().slice(0, MAX_LISTED_REQUESTS);
  const failed = tracker.failed().slice(0, MAX_LISTED_REQUESTS);
  if (unanswered.length) lines.push(`requests with no answer: ${unanswered.join(', ')}`);
  if (failed.length) lines.push(`failed requests: ${failed.join(', ')}`);
  return lines;
}

// Waits for main.js's async boot (settings load, nav handlers, listeners) to
// finish. A spec that loads the real app calls it right after `goto`, or it acts
// on a page whose buttons and listeners don't exist yet (#1511, #1523). Polling
// fails fast with "received 'waiting'" when the boot never finishes, instead of
// at the test timeout. A reload mid-poll (Vite re-optimising its deps) destroys
// the page's context and makes `evaluate` throw, which `expect.poll` doesn't
// retry, so that reads as 'navigating' and the poll carries on. The short
// intervals matter: `expect.poll`'s defaults (100, 250, 500, then 1000 ms) saw a
// boot that ended 0.9 s after load only at 1.85 s, which across every spec and
// shard is real CI time (#1625).
//
// Side effect: a boot still waiting after `retryAfterMs` makes the page reload
// once, and the rest of `timeoutMs` is for the reloaded page (`retryAfterMs`
// at or above `timeoutMs` turns the reload off). Every stalled CI boot whose log
// names its requests had one script refused a connection (#1801), which `goto`
// itself meets by loading again (refused_loads.js), so a boot that still stalls
// here most likely did for another reason. The reload can hide a real boot bug,
// so a rescued boot is never silent: it logs one `waitForBoot: boot stalled`
// line and adds a `boot-reloaded` annotation to the test, naming the state, the
// scripts that had arrived and what got no answer.
// A boot that fails again after the reload fails with the same facts.
export async function waitForBoot(page, { timeoutMs = BOOT_TIMEOUT_MS, retryAfterMs = BOOT_RETRY_MS } = {}) {
  const tracker = trackRequests(page);
  const startedAt = Date.now();
  const pollBoot = (ms) => expect
    .poll(
      () => page.evaluate(() => window.dodStudioBoot?.state()).catch(() => 'navigating'),
      { message: "main.js's boot finished", timeout: ms, intervals: [50, 100, 250] },
    )
    .toBe('started');
  const readState = () => page.evaluate(() => window.dodStudioBoot?.state()).catch(() => 'unreadable');
  let stalled = null;
  if (retryAfterMs < timeoutMs) {
    try {
      await pollBoot(retryAfterMs);
      return;
    } catch {
      stalled = {
        state: await readState(),
        scripts: tracker.scripts(),
        lines: requestLines(tracker),
      };
      tracker.reset();
      // 'commit' returns when the page's answer starts: the default waits for
      // `load`, which never comes while a module request is unanswered.
      const left = Math.max(timeoutMs - (Date.now() - startedAt), 1000);
      await page.reload({ waitUntil: 'commit', timeout: left }).catch(() => {}); // a reload that fails shows as the poll below failing, with the requests
    }
  }
  const left = Math.max(timeoutMs - (Date.now() - startedAt), 1000);
  try {
    await pollBoot(stalled ? left : timeoutMs);
  } catch (poll) {
    const state = await readState();
    const lines = [
      `${bootFailureMessage(state, tracker.scripts())}${stalled ? ` (reloaded once after ${retryAfterMs} ms)` : ''}`,
      ...requestLines(tracker),
      poll.message,
    ];
    if (stalled) lines.splice(1, 0, `before the reload: boot state '${stalled.state}', ${stalled.scripts} scripts arrived`, ...stalled.lines);
    throw new Error(lines.join('\n'));
  }
  if (stalled) {
    const description = [`boot stalled for ${retryAfterMs} ms and was reloaded: state '${stalled.state}', ${stalled.scripts} scripts arrived`, ...stalled.lines].join('; ');
    console.warn(`waitForBoot: ${description}`);
    try {
      test.info().annotations.push({ type: 'boot-reloaded', description });
    } catch {
      // Called outside a running test: the console line above is the record.
    }
  }
}

export { expect };
