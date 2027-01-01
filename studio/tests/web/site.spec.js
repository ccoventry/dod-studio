// The built web analyzer on a real demo (#238). Its report tabs are Studio's
// modules, so this is what notices a Studio change that breaks the site: a
// missing module or style, text the site has no words for, a Tauri call.
import { test as base, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';

const FIXTURE = new URL('../../../test-fixtures/ci_fixture.dem', import.meta.url);
const RECORDER = 'CI_FIXTURE DEMO TESTER';

/** Something every tab of the fixture's report shows. */
const TAB_TEXT = {
  summary: 'dod_anzio',
  scoreboard: RECORDER,
  'player-details': 'Weapon Breakdown',
  'team-details': 'Team Weapon Performance',
  timeline: 'Team Score Timeline',
  rounds: 'Kills by Winner',
  flags: 'Held at the end by',
  chat: 'Follow me',
};

const test = base.extend({
  // Fails a test whose page threw, logged an error or had a request fail.
  // A test that causes some on purpose lists them in `problems.expected`
  // (predicates); they are dropped at the check, whenever they arrive.
  problems: [async ({ page }, use) => {
    const problems = [];
    problems.expected = [];
    page.on('pageerror', (err) => problems.push(`uncaught: ${err.message}`));
    page.on('console', (msg) => { if (msg.type() === 'error') problems.push(`console: ${msg.text()}`); });
    page.on('requestfailed', (req) => problems.push(`request failed: ${req.url()}`));
    await use(problems);
    expect(problems.filter((p) => !problems.expected.some((isExpected) => isExpected(p)))).toEqual([]);
  }, { auto: true }],
});

const demoFile = (name, buffer) => ({ name, mimeType: 'application/octet-stream', buffer });
const openTab = (page, tab) => page.locator(`.analyzer-subtab-btn[data-subtab="${tab}"]`).click();
const report = (page) => page.locator('#analyzer-tab-content');

/** `bytes` with every `from` replaced by `to`; the same length, so the demo still parses. */
function withText(bytes, from, to) {
  expect(to).toHaveLength(from.length);
  const out = Buffer.from(bytes);
  let count = 0;
  for (let at = out.indexOf(from); at !== -1; at = out.indexOf(from, at + to.length)) {
    out.write(to, at, 'latin1');
    count++;
  }
  expect(count, `"${from}" in the fixture`).toBeGreaterThan(0);
  return out;
}

test('every tab draws a dropped demo, styled and with no missing text', async ({ page }) => {
  await page.goto('./');
  await expect(report(page)).toHaveText('Drop a .dem file, or click to browse for one.');

  await page.setInputFiles('#file-input', demoFile('ci_fixture.dem', readFileSync(FIXTURE)));
  await expect(page.locator('#current-file')).toHaveText('ci_fixture.dem');

  const tabs = await page.locator('.analyzer-subtab-btn').evaluateAll((els) => els.map((el) => el.dataset.subtab));
  expect(tabs).toEqual(Object.keys(TAB_TEXT));
  for (const tab of tabs) {
    await openTab(page, tab);
    await expect(report(page), tab).toContainText(TAB_TEXT[tab]);
    await expect(report(page), tab).not.toContainText(/undefined|NaN|\[object/);
  }

  // A dropped file has no folder to show.
  await openTab(page, 'summary');
  await expect(report(page)).not.toContainText('File path');
  // Studio's stylesheets came along: one rule from each.
  await expect(page.locator('.analyzer-summary-grid')).toHaveCSS('display', 'grid');
  await expect(page.locator('.egui-panel').last()).toHaveCSS('background-color', 'rgb(30, 30, 30)');
});

test('names, chat and file names from a demo are shown as text, never run as HTML', async ({ page }) => {
  const hostileName = '<img src onerror=p() >';
  const hostileServer = '<b>x</b>';
  let demo = withText(readFileSync(FIXTURE), RECORDER, hostileName);
  demo = withText(demo, 'DoD v1.2', hostileServer);
  await page.addInitScript(() => { window.p = () => { window.scriptRan = true; }; });
  await page.goto('./');
  const fileName = '<img src onerror=p()>.dem';
  await page.setInputFiles('#file-input', demoFile(fileName, demo));
  await expect(page.locator('#current-file')).toHaveText(fileName);

  await expect(report(page)).toContainText(hostileServer);
  await expect(report(page)).toContainText(fileName);
  for (const tab of Object.keys(TAB_TEXT)) {
    await openTab(page, tab);
    if (['summary', 'scoreboard', 'flags', 'chat'].includes(tab)) await expect(report(page), tab).toContainText(hostileName);
    if (tab === 'player-details') {
      await page.locator('#player-details-select').selectOption({ label: hostileName });
      await expect(page.locator('.analyzer-hero-name')).toHaveText(hostileName);
    }
    await expect(page.locator('#app img, #app b'), tab).toHaveCount(0);
  }
  expect(await page.evaluate(() => window.scriptRan)).toBeUndefined();
});

test('an analyzer file that fails to download says to reload, and a later drop works', async ({ page, problems }) => {
  await page.route('**/*.wasm', (route) => route.fulfill({ status: 404 }));
  await page.goto('./');
  const demo = demoFile('ci_fixture.dem', readFileSync(FIXTURE));
  await page.setInputFiles('#file-input', demo);
  await expect(report(page)).toHaveText(/could not load\. Reload the page and try again\.$/);
  // The worker and the page log the failed file; that is the point here.
  const expectedLogs = ['console: The analyzer did not load', 'console: Failed to analyze'];
  await expect.poll(() => expectedLogs.filter((prefix) => !problems.some((p) => p.startsWith(prefix))))
    .toEqual([]);
  // These reports reach the test on separate channels, which ones come varies
  // by run (Chromium may end the 404'd file as failed or as finished), and each
  // may be late, so no moment in the test is safe to clear them (#2083). They
  // are expected instead; one from the second drop would mean it failed, which
  // the summary check below catches.
  problems.expected.push(
    (p) => p.startsWith('request failed: ') && p.endsWith('.wasm'),
    (p) => expectedLogs.some((prefix) => p.startsWith(prefix)),
  );

  await page.unroute('**/*.wasm');
  await page.setInputFiles('#file-input', demo);
  await expect(page.locator('#current-file')).toHaveText('ci_fixture.dem');
  await expect(report(page)).toContainText(TAB_TEXT.summary);
});

test('a demo of several maps gets a notice above every tab, and only with its own report (#2273)', async ({ page, problems }) => {
  // The fixture holds one map: the worker's answer is given `window.recorded`.
  await page.addInitScript(() => {
    const Real = window.Worker;
    window.Worker = class extends Real {
      set onmessage(handler) {
        super.onmessage = (e) => {
          if (e.data.type === 'done' && window.recorded) e.data.analysis.state.signon_maps = window.recorded;
          handler(e);
        };
      }
    };
  });
  await page.goto('./');
  const demo = demoFile('ci_fixture.dem', readFileSync(FIXTURE));
  const notice = page.locator('#several-maps-notice');
  await expect(notice).toBeHidden();

  await page.evaluate(() => { window.recorded = ['dod_anzio', 'dod_flash']; });
  await page.setInputFiles('#file-input', demo);
  await expect(notice).toHaveText('This demo recorded 2 maps (dod_anzio, dod_flash). '
    + 'This report covers only the first. The DoD Studio app can split it into one demo per map.');
  await openTab(page, 'scoreboard');
  await expect(notice).toBeVisible();

  // A demo that fails takes the last report with it, the notice too.
  await page.setInputFiles('#file-input', demoFile('broken.dem', Buffer.from('not a demo')));
  await expect(report(page)).toContainText('Failed to analyze demo');
  await expect(notice).toBeHidden();
  await openTab(page, 'summary');
  await expect(report(page)).not.toContainText(TAB_TEXT.summary);
  problems.expected.push((p) => p.startsWith('console: Failed to analyze'));

  await page.evaluate(() => { window.recorded = null; });
  await page.setInputFiles('#file-input', demo);
  await expect(report(page)).toContainText(TAB_TEXT.summary);
  await expect(notice).toBeHidden();
});

test('a batch lists every demo, and a file that is no demo says why', async ({ page, problems }) => {
  await page.goto('./');
  await page.setInputFiles('#file-input', [
    demoFile('broken.dem', Buffer.from('not a demo')),
    demoFile('good.dem', readFileSync(FIXTURE)),
  ]);
  await expect(page.locator('#batch-summary')).toContainText('1 of 2 analyzed, 1 failed');
  await expect(page.locator('.batch-row.failed .batch-status')).toContainText('cannot parse demo');
  await expect(page.locator('#current-file')).toHaveText('good.dem');
  await expect(report(page)).toContainText(TAB_TEXT.summary);

  await page.setInputFiles('#file-input', demoFile('broken.dem', Buffer.from('not a demo')));
  await expect(report(page)).toContainText('Failed to analyze demo: Parse error: cannot parse demo');
  // main.js logs each failed demo; those two lines are the only ones allowed.
  expect(problems.splice(0).filter((p) => !p.startsWith('console: Failed to analyze'))).toEqual([]);
});
