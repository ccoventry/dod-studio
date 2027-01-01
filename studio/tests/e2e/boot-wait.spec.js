// waitForBoot's failure says what the page was doing (#1625), on a page that
// is not the app: a stand-in `dodStudioBoot` in each state.
import { test, expect, waitForBoot, bootFailureMessage } from './fixtures.js';
import { MAX_LOADS } from './refused_loads.js';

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

// A stand-in page for the stalls below: `bootState(load)` is the boot state
// each load reports, `extra` goes in its head. Counts its loads.
async function routePage(page, { bootState, extra = '' }) {
  const seen = { loads: 0 };
  await page.route('**/stalled-boot.html', (route) => {
    seen.loads += 1;
    const state = bootState(seen.loads);
    return route.fulfill({
      contentType: 'text/html',
      body: `<script>window.dodStudioBoot = { state: () => "${state}" };</script>${extra}`,
    });
  });
  return seen;
}

test('a boot that stalls on its first load is reloaded once, then waited for, and says so (#1801)', async ({ page }, testInfo) => {
  const seen = await routePage(page, { bootState: (load) => (load === 1 ? 'waiting' : 'started') });
  await page.goto('/stalled-boot.html');
  await waitForBoot(page, { timeoutMs: 3000, retryAfterMs: 500 });
  expect(seen.loads).toBe(2);
  const note = testInfo.annotations.find((a) => a.type === 'boot-reloaded');
  expect(note?.description).toContain("boot stalled for 500 ms and was reloaded: state 'waiting'");
});

test('a boot that stalls on the reload too still fails, naming the reload (#1801)', async ({ page }) => {
  const seen = await routePage(page, { bootState: () => 'waiting' });
  await page.goto('/stalled-boot.html');
  const failure = await waitForBoot(page, { timeoutMs: 1500, retryAfterMs: 500 }).then(() => null, (e) => e.message);
  expect(seen.loads).toBe(2);
  expect(failure).toContain("boot state 'waiting'");
  expect(failure).toContain('reloaded once after 500 ms');
  expect(failure).toContain("before the reload: boot state 'waiting'");
});

test('a module that never answers fails inside the wait and is named, reload included (#1801)', async ({ page }) => {
  const seen = await routePage(page, { bootState: () => 'waiting', extra: '<script type="module" src="/never-answers.js"></script>' });
  await page.route('**/never-answers.js', () => {}); // never fulfilled: the page's load event never comes
  await page.goto('/stalled-boot.html', { waitUntil: 'commit' });
  const started = Date.now();
  const failure = await waitForBoot(page, { timeoutMs: 3000, retryAfterMs: 1000 }).then(() => null, (e) => e.message);
  expect(Date.now() - started).toBeLessThan(5000);
  expect(seen.loads).toBe(2);
  expect(failure).toContain('reloaded once after 1000 ms');
  expect(failure).toMatch(/requests with no answer: .*never-answers\.js/);
});

test('a script that fails to load is listed in the failure (#1801)', async ({ page }) => {
  await routePage(page, { bootState: () => 'waiting', extra: '<script src="/refused.js"></script>' });
  await page.route('**/refused.js', (route) => route.abort('connectionrefused'));
  await page.goto('/stalled-boot.html');
  const failure = await waitForBoot(page, { timeoutMs: 400 }).then(() => null, (e) => e.message);
  expect(failure).toMatch(/failed requests: .*refused\.js \(net::ERR_CONNECTION_REFUSED\)/);
});

test('a request started before waitForBoot was called is listed (#1801)', async ({ page }) => {
  await routePage(page, { bootState: () => 'waiting', extra: '<script>fetch("/hangs-forever");</script>' });
  await page.route('**/hangs-forever', () => {});
  await page.goto('/stalled-boot.html');
  const failure = await waitForBoot(page, { timeoutMs: 400 }).then(() => null, (e) => e.message);
  expect(failure).toMatch(/requests with no answer: .*hangs-forever/);
});

test("the failure counts the scripts that arrived, not the page's capped timing buffer (#1801)", async ({ page }) => {
  await routePage(page, { bootState: () => 'waiting', extra: '<script src="/one.js"></script><script src="/two.js"></script>' });
  await page.route('**/*.js', (route) => route.fulfill({ contentType: 'text/javascript', body: '' }));
  await page.goto('/stalled-boot.html');
  const failure = await waitForBoot(page, { timeoutMs: 400 }).then(() => null, (e) => e.message);
  expect(failure).toContain(bootFailureMessage('waiting', 2));
});

// A page whose one module needs `/needed.js`, whose connection is refused on
// the loads `refusedOn` says, as the CI runners do now and then.
async function routeRefusedModule(page, refusedOn) {
  const seen = { loads: 0 };
  await page.route('**/refused-module.html', (route) => {
    seen.loads += 1;
    return route.fulfill({
      contentType: 'text/html',
      body: "<script type=\"module\">import '/needed.js'; window.__harnessReady = true;</script>",
    });
  });
  await page.route('**/needed.js', (route) => (refusedOn(seen.loads)
    ? route.abort('connectionrefused')
    : route.fulfill({ contentType: 'text/javascript', body: '' })));
  return seen;
}

test('a page whose script was refused a connection is loaded again at once, and says so (#1801, #2139)', async ({ page }, testInfo) => {
  const seen = await routeRefusedModule(page, (load) => load === 1);
  await page.goto('/refused-module.html');
  expect(await page.evaluate(() => window.__harnessReady)).toBe(true);
  expect(seen.loads).toBe(2);
  const note = testInfo.annotations.find((a) => a.type === 'load-retried');
  expect(note?.description).toMatch(/connection refused for: .*needed\.js/);
});

test('a script refused on every load is left to fail the test (#1801)', async ({ page }) => {
  const seen = await routeRefusedModule(page, () => true);
  await page.goto('/refused-module.html');
  expect(await page.evaluate(() => window.__harnessReady)).toBeUndefined();
  expect(seen.loads).toBe(MAX_LOADS);
});
