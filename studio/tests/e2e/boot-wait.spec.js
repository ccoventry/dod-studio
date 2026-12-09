// waitForBoot's failure says what the page was doing (#1625), on a page that
// is not the app: a stand-in `dodStudioBoot` in each state.
import { test, expect, waitForBoot, bootFailureMessage } from './fixtures.js';

test('a boot that never finishes fails with its state and the scripts loaded', async ({ page }) => {
  await page.setContent('<script>window.dodStudioBoot = { state: () => "waiting" };</script>');
  const failure = await waitForBoot(page, { timeoutMs: 400 }).then(() => null, (e) => e.message);
  expect(failure).toContain(bootFailureMessage('waiting', 0));
  expect(failure).toContain("main.js's boot finished");
});

test('a boot that finishes late is waited for', async ({ page }) => {
  await page.setContent('<script>window.dodStudioBoot = { state: () => (performance.now() > 600 ? "started" : "waiting") };</script>');
  await waitForBoot(page, { timeoutMs: 5000 });
});

test('a page with no boot object at all says so', async ({ page }) => {
  await page.setContent('<p>nothing</p>');
  const failure = await waitForBoot(page, { timeoutMs: 300 }).then(() => null, (e) => e.message);
  expect(failure).toContain("boot state 'undefined'");
});

test('a boot that stalls on its first load is reloaded once, then waited for (#1801)', async ({ page }) => {
  let loads = 0;
  await page.route('**/stalled-boot.html', (route) => {
    loads += 1;
    const state = loads === 1 ? '"waiting"' : '"started"';
    return route.fulfill({ contentType: 'text/html', body: `<script>window.dodStudioBoot = { state: () => ${state} };</script>` });
  });
  await page.goto('/stalled-boot.html');
  await waitForBoot(page, { timeoutMs: 3000, retryAfterMs: 500 });
  expect(loads).toBe(2);
});

test('a boot that stalls on the reload too still fails, naming the reload (#1801)', async ({ page }) => {
  await page.route('**/stalled-boot.html', (route) => route.fulfill({
    contentType: 'text/html',
    body: '<script>window.dodStudioBoot = { state: () => "waiting" };</script>',
  }));
  await page.goto('/stalled-boot.html');
  const failure = await waitForBoot(page, { timeoutMs: 1500, retryAfterMs: 500 }).then(() => null, (e) => e.message);
  expect(failure).toContain("boot state 'waiting'");
  expect(failure).toContain('reloaded once after 500 ms');
});
