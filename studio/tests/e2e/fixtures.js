// Shared Playwright `test` for every spec. It fails a test when the page throws
// an uncaught error or leaves a promise rejection unhandled (both arrive as
// `pageerror`), so a pane that crashes on boot can no longer pass quietly
// against the IPC mock's `undefined` answers.
//
// Import `test` and `expect` from here, never from '@playwright/test'.
import { test as base, expect } from '@playwright/test';

// Errors a test may leave behind. Each entry says why; keep this list short and
// fix the cause instead of adding to it. `pattern` is matched against the
// error's message.
export const ALLOWED_PAGE_ERRORS = [];

export function isAllowedPageError(message, allowed = ALLOWED_PAGE_ERRORS) {
  return allowed.some((entry) => entry.pattern.test(message));
}

export const test = base.extend({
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

// How long `waitForBoot` waits: the page's own boot watchdog deadline
// (`public/boot_watchdog.js`, 20 s; `src/e2e_tooling_pins.test.js` keeps the two
// equal). At that deadline the page reloads itself once and only a second 20 s
// later says 'stuck', so this timeout ends the wait while the page is
// reloading: a boot that never finishes still fails here, and the failure says
// the state and how many scripts had loaded. It was 15 s, under the page's own
// limit, and the grouped-half test missed it once on CI (dev push of #1655);
// the cause was never seen: local boots take about 0.5 s, so that failure was
// either a very slow runner or a stuck boot, and the message now says which.
const BOOT_TIMEOUT_MS = 20000;
// A boot still waiting after this long is reloaded once (see waitForBoot).
const BOOT_RETRY_MS = 8000;

/** The failure text of a boot that did not finish: the page's state and the scripts it had loaded. */
export function bootFailureMessage(state, scripts) {
  return `main.js's boot did not finish within the wait: boot state '${state}', ${scripts} of the page's scripts loaded`;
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
export async function waitForBoot(page, { timeoutMs = BOOT_TIMEOUT_MS, retryAfterMs = BOOT_RETRY_MS } = {}) {
  // What the page asked for and never got: on a stalled boot this is the cause.
  const waiting = new Set();
  const failedRequests = [];
  const forget = (request) => waiting.delete(request.url());
  const onRequest = (request) => waiting.add(request.url());
  const onFailed = (request) => {
    forget(request);
    failedRequests.push(`${request.url()} (${request.failure()?.errorText})`);
  };
  page.on('request', onRequest);
  page.on('requestfinished', forget);
  page.on('requestfailed', onFailed);
  const pollBoot = (ms) => expect
    .poll(
      () => page.evaluate(() => window.dodStudioBoot?.state()).catch(() => 'navigating'),
      { message: "main.js's boot finished", timeout: ms, intervals: [50, 100, 250] },
    )
    .toBe('started');
  let reloaded = false;
  try {
    if (retryAfterMs < timeoutMs) {
      try {
        await pollBoot(retryAfterMs);
        return;
      } catch {
        // A local boot takes 0.3 to 3 s. One that stalls this long is the dev
        // server not answering a module request (#1801): CI saw 90 to 246 of
        // the page's scripts loaded and then nothing for 20 s. A reload is
        // what the page's own watchdog does at 20 s, and a boot that is
        // really broken fails again below, so the retry hides nothing.
        reloaded = true;
        await page.reload().catch(() => {}); // a reload cut short by a navigation: the poll below says what the page did
      }
    }
    await pollBoot(reloaded ? timeoutMs - retryAfterMs : timeoutMs);
  } catch (poll) {
    const seen = await page
      .evaluate(() => ({
        state: window.dodStudioBoot?.state(),
        scripts: performance.getEntriesByType('resource').filter((e) => /\.js(\?|$)/.test(e.name)).length,
      }))
      .catch(() => ({ state: 'unreadable', scripts: 0 }));
    const stalled = [...waiting].slice(0, 5);
    throw new Error(`${bootFailureMessage(seen.state, seen.scripts)}${reloaded ? ` (reloaded once after ${retryAfterMs} ms)` : ''}
${stalled.length ? `requests with no answer: ${stalled.join(', ')}
` : ''}${failedRequests.length ? `failed requests: ${failedRequests.slice(0, 5).join(', ')}
` : ''}${poll.message}`);
  } finally {
    page.off('request', onRequest);
    page.off('requestfinished', forget);
    page.off('requestfailed', onFailed);
  }
}

export { expect };
