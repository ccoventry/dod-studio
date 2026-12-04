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
export async function waitForBoot(page, { timeoutMs = BOOT_TIMEOUT_MS } = {}) {
  try {
    await expect
      .poll(
        () => page.evaluate(() => window.dodStudioBoot?.state()).catch(() => 'navigating'),
        { message: "main.js's boot finished", timeout: timeoutMs, intervals: [50, 100, 250] },
      )
      .toBe('started');
  } catch (poll) {
    const seen = await page
      .evaluate(() => ({
        state: window.dodStudioBoot?.state(),
        scripts: performance.getEntriesByType('resource').filter((e) => /\.js(\?|$)/.test(e.name)).length,
      }))
      .catch(() => ({ state: 'unreadable', scripts: 0 }));
    throw new Error(`${bootFailureMessage(seen.state, seen.scripts)}
${poll.message}`);
  }
}

export { expect };
