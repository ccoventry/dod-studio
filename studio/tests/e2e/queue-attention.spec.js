// The Master Demo Queue's needs-attention panel (#2065), driven against
// tests/e2e/queue-attention.html: a row per demo that needs a split, a
// repair or a look, each naming the demo file, with the queue rows' own
// buttons kept as they are. Group offers are in demo-groups.spec.js.
import { test, expect } from './fixtures.js';

const rows = (page) => page.locator('#queue-attention-rows .queue-attention-row');
const rowFor = (page, name) => rows(page).filter({ hasText: name });

test.beforeEach(async ({ page }) => {
  await page.goto('/tests/e2e/queue-attention.html');
  await page.waitForFunction(() => window.__harnessReady === true);
});

test('lists each demo that needs something, naming its file, and no other', async ({ page }) => {
  await expect(rows(page)).toHaveCount(3);
  await expect(rowFor(page, 'two_maps.dem')).toContainText('2 maps in one file');
  await expect(rowFor(page, 'broken.dem')).toContainText('damaged partway');
  await expect(rowFor(page, 'frozen.dem')).toContainText('no camera data');
  await expect(rowFor(page, 'fine.dem')).toHaveCount(0);
  await expect(rowFor(page, 'done.dem')).toHaveCount(0);
  await page.screenshot({ path: process.env.PANEL_SHOT || 'test-results/queue-attention.png', clip: { x: 0, y: 0, width: 1280, height: 200 } });
});

test('the queue rows keep their own buttons', async ({ page }) => {
  const tr = page.locator('#master-demo-table-body tr', { hasText: 'two_maps.dem' });
  await expect(tr.locator('.multimap-split-btn')).toBeVisible();
  await expect(page.locator('#master-demo-table-body tr', { hasText: 'broken.dem' }).locator('.damaged-repair-btn')).toBeVisible();
});

test('the panel Split runs the same split, and the row goes once it is split', async ({ page }) => {
  await rowFor(page, 'two_maps.dem').locator('.multimap-split-btn').click();
  await expect(page.locator('#result')).toHaveText('split two_maps.dem');
  await page.evaluate(() => {
    window.__mockInvokeHandlers.demo_split_status = () => ({ split: true, files: [] });
    window.__finishRow();
  });
  await page.evaluate(() => new Promise((r) => setTimeout(r, 3200)));
  await page.evaluate(() => window.__redraw());
  await expect(rowFor(page, 'two_maps.dem')).toHaveCount(0);
});

test('the panel Repair runs the same repair', async ({ page }) => {
  await rowFor(page, 'broken.dem').locator('.damaged-repair-btn').click();
  await expect(page.locator('#result')).toHaveText('repair broken.dem');
});

test('a dismiss hides the row until the project is opened again', async ({ page }) => {
  await rowFor(page, 'frozen.dem').locator('.queue-attention-dismiss').click();
  await expect(rows(page)).toHaveCount(2);
  await page.evaluate(() => window.__redraw());
  await expect(rowFor(page, 'frozen.dem')).toHaveCount(0);
  await page.evaluate(() => { window.__reopen(); window.__redraw(); });
  await expect(rowFor(page, 'frozen.dem')).toHaveCount(1);
});

test('the panel is hidden with no rows and no maps', async ({ page }) => {
  await page.evaluate(() => { window.__redraw(); });
  await expect(page.locator('#queue-attention-panel')).toBeVisible();
  for (const name of ['two_maps.dem', 'broken.dem', 'frozen.dem']) await rowFor(page, name).locator('.queue-attention-dismiss').click();
  await expect(page.locator('#queue-attention-panel')).toBeHidden();
});
