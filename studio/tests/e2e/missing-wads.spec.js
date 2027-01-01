// missing_wads.js and the Maps needed banner's WAD rows (#1592): a map that
// takes a texture from a WAD the game can't find stops the game as it loads.
import { test, expect } from './fixtures.js';

const MB = 1024 * 1024;
const ANJOU = { demoPath: 'C:/d/k4.dem', demoName: 'k4.dem', mapName: 'dod_anjou_a5', wads: ['anjou2.wad'] };

async function loadHarness(page, handlers) {
  await page.addInitScript((h) => {
    window.__mockInvokeHandlers = {
      demo_missing_wads: () => h.found,
      check_demo_maps: () => h.rows,
    };
  }, handlers);
  await page.goto('/tests/e2e/missing-wads.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

test('the ask names the map, its WAD and its demo, gets the WAD with its progress, then goes on', async ({ page }) => {
  await loadHarness(page, { found: [ANJOU], rows: [] });
  page.evaluate(() => window.__confirm(['C:/d/k4.dem']));
  await expect(page.locator('#themed-confirm-title')).toHaveText('A map is missing a WAD file');
  await expect(page.locator('#themed-confirm-details')).toContainText('dod_anjou_a5');
  await expect(page.locator('#themed-confirm-details')).toContainText('Needs anjou2.wad: k4.dem');
  await page.getByRole('button', { name: 'Get WADs and go on' }).click();

  const line = page.locator('#wad-download-line');
  await expect(line).toHaveText('Getting anjou2.wad…');
  await page.evaluate((mb) => window.__mockEmit('wad_download_progress', { wad: 'anjou2.wad', index: 1, count: 1, step: 'copying', done: 7 * mb, total: 14 * mb }), MB);
  await expect(line).toHaveText('Getting anjou2.wad: 7 of 14 MB');
  expect(await page.locator('#wad-download-bar').evaluate((b) => [b.value, b.max])).toEqual([7 * MB, 14 * MB]);

  await page.evaluate(() => window.__finishWads());
  await expect(page.locator('#result')).toHaveText('true');
  await expect(page.locator('#wad-download-status')).toHaveCount(0);
});

test('Cancel stops the launch, and a map with all its WADs asks nothing', async ({ page }) => {
  await loadHarness(page, { found: [ANJOU], rows: [] });
  page.evaluate(() => window.__confirm(['C:/d/k4.dem']));
  await page.click('#themed-confirm-cancel-btn');
  await expect(page.locator('#result')).toHaveText('false');

  await loadHarness(page, { found: [], rows: [] });
  await page.evaluate(() => window.__confirm(['C:/d/ok.dem']));
  await expect(page.locator('#result')).toHaveText('true');
  await expect(page.locator('#themed-confirm-modal')).toBeHidden();
});

test('the banner lists the WAD a map needs and Get WADs clears it', async ({ page }) => {
  await loadHarness(page, {
    found: [],
    rows: [{ state: 'ok', mapName: 'dod_anjou_a5', demoName: 'k4.dem', demoPath: 'C:/d/k4.dem', expectedChecksum: 1, missingWads: ['anjou2.wad'] }],
  });
  await page.evaluate(() => window.__banner(['C:/d/k4.dem']));
  const row = page.locator('.map-warning-row[data-map="dod_anjou_a5"]');
  await expect(row).toContainText('needs anjou2.wad');
  await expect(row).toContainText('k4.dem');
  await row.getByRole('button', { name: 'Get WADs' }).click();
  await expect(page.locator('#wad-download-line')).toHaveText('Getting anjou2.wad…');
  await page.evaluate(() => window.__finishWads());
  await expect(page.locator('#map-warning-banner')).toBeHidden();
});

test('Cancel beside the bar stops Get WADs and the launch, with no error toast (#1616)', async ({ page }) => {
  await loadHarness(page, { found: [ANJOU], rows: [] });
  page.evaluate(() => window.__confirm(['C:/d/k4.dem']));
  await page.getByRole('button', { name: 'Get WADs and go on' }).click();
  await expect(page.locator('#wad-download-line')).toHaveText('Getting anjou2.wad…');

  await page.locator('#wad-download-cancel').click();
  await expect(page.locator('#result')).toHaveText('false');
  await expect(page.locator('#wad-download-status')).toHaveCount(0);
  await expect(page.getByText('Get WADs cancelled: anjou2.wad not in dod_addon')).toBeVisible();
  await expect(page.getByText('Could not get anjou2.wad')).toHaveCount(0);
  const jobs = await page.evaluate(() => window.__jobs);
  expect(jobs.get).toHaveLength(1);
  expect(jobs.cancel).toEqual(jobs.get);
});

test("the banner's Cancel stops a WAD row's Get WADs too, and the row stays (#1616)", async ({ page }) => {
  await loadHarness(page, {
    found: [],
    rows: [{ state: 'ok', mapName: 'dod_anjou_a5', demoName: 'k4.dem', demoPath: 'C:/d/k4.dem', expectedChecksum: 1, missingWads: ['anjou2.wad'] }],
  });
  await page.evaluate(() => window.__banner(['C:/d/k4.dem']));
  const row = page.locator('.map-warning-row[data-map="dod_anjou_a5"]');
  await row.getByRole('button', { name: 'Get WADs' }).click();
  await expect(page.locator('#wad-download-line')).toHaveText('Getting anjou2.wad…');
  // One bar for the download: the banner's own line and bar stay out of it (#1617).
  await expect(page.locator('#map-download-bar')).toBeHidden();
  await expect(page.locator('#map-download-line')).toBeHidden();
  await page.locator('#map-download-cancel-btn').click();
  await expect(page.locator('#wad-download-status')).toHaveCount(0);
  await expect(row).toContainText('needs anjou2.wad');
  const jobs = await page.evaluate(() => window.__jobs);
  expect(jobs.cancel).toEqual(jobs.get);
});

test("the banner's cancelled toast names the WAD rows its Cancel skipped (#1641 review)", async ({ page }) => {
  await loadHarness(page, {
    found: [],
    rows: [
      { state: 'missing', mapName: 'dod_x', demoName: 'a.dem', demoPath: 'C:/d/a.dem', expectedChecksum: 1 },
      { state: 'ok', mapName: 'dod_anjou_a5', demoName: 'k4.dem', demoPath: 'C:/d/k4.dem', expectedChecksum: 1, missingWads: ['anjou2.wad'] },
    ],
  });
  await page.evaluate(() => window.__banner(['C:/d/a.dem', 'C:/d/k4.dem']));
  await page.locator('#map-download-all-btn').click();
  await expect(page.locator('#map-download-line')).toHaveText('Downloading dod_x (1 of 2)…');
  await page.locator('#map-download-cancel-btn').click();
  await expect(page.getByText('Download cancelled: dod_x, anjou2.wad not in place')).toBeVisible();
  await expect(page.locator('#wad-download-status')).toHaveCount(0);
  expect(await page.evaluate(() => window.__jobs.get)).toHaveLength(0);
});

test("Download all with a WAD row before a map row: the banner's line shows again for the map (#1617 review)", async ({ page }) => {
  await loadHarness(page, {
    found: [],
    rows: [
      { state: 'ok', mapName: 'dod_anjou_a5', demoName: 'k4.dem', demoPath: 'C:/d/k4.dem', expectedChecksum: 1, missingWads: ['anjou2.wad'] },
      { state: 'missing', mapName: 'dod_x', demoName: 'a.dem', demoPath: 'C:/d/a.dem', expectedChecksum: 1 },
    ],
  });
  await page.evaluate(() => window.__banner(['C:/d/k4.dem', 'C:/d/a.dem']));
  await page.locator('#map-download-all-btn').click();
  await expect(page.locator('#wad-download-line')).toHaveText('Getting anjou2.wad…');
  await expect(page.locator('#map-download-line')).toBeHidden();
  await expect(page.locator('#map-download-bar')).toBeHidden();
  await page.evaluate(() => window.__finishWads());
  await expect(page.locator('#map-download-line')).toBeVisible();
  await expect(page.locator('#map-download-line')).toHaveText('Downloading dod_x (2 of 2)…');
  await page.evaluate(() => window.__finishMap());
});

test('a failure that is not a cancel is a failure even after Cancel was pressed (#1650)', async ({ page }) => {
  await loadHarness(page, {
    found: [],
    rows: [{ state: 'missing', mapName: 'dod_x', demoName: 'a.dem', demoPath: 'C:/d/a.dem', expectedChecksum: 1 }],
  });
  await page.evaluate(() => {
    window.__mockInvokeHandlers.cancel_map_download = () => {};
    window.__failMap = null;
    window.__mockInvokeHandlers.download_map = () => new Promise((_, reject) => {
      window.__failMap = () => reject({ message: 'mirror served the wrong build', cancelled: false });
    });
  });
  await page.evaluate(() => window.__banner(['C:/d/a.dem']));
  await page.locator('#map-download-all-btn').click();
  await expect(page.locator('#map-download-line')).toHaveText('Downloading dod_x…');
  await page.locator('#map-download-cancel-btn').click();
  await page.evaluate(() => window.__failMap());
  await expect(page.getByText('Could not install dod_x: mirror served the wrong build')).toBeVisible();
  await expect(page.getByText(/Download cancelled/)).toHaveCount(0);
});
