// Draggable splits (#47): Capture Studio's queue / details panes and the Demo
// Analyzer's Demos panel / report. Drives the real app shell against mocked IPC.
import { test, expect, waitForBoot } from './fixtures.js';

test.use({ viewport: { width: 1600, height: 900 } });

async function boot(page, savedSettings = {}) {
  await page.addInitScript((saved) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [], ...saved }),
      scan_demo_folders: () => [],
    };
  }, savedSettings);
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#capture-split-handle')).toBeVisible();
}

const width = (page, sel) => page.locator(sel).evaluate((el) => el.getBoundingClientRect().width);
const height = (page, sel) => page.locator(sel).evaluate((el) => el.getBoundingClientRect().height);

async function drag(page, sel, dx, dy) {
  const box = await page.locator(sel).boundingBox();
  const x = box.x + box.width / 2;
  const y = box.y + box.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx / 2, y + dy / 2);
  await page.mouse.move(x + dx, y + dy);
  await page.mouse.up();
}

const lastSavedSettings = (page) => page.evaluate(() => {
  const saves = window.__mockInvocations.filter((c) => c.cmd === 'save_settings');
  return saves.length ? saves[saves.length - 1].args.settings : null;
});

test('Capture Studio starts with the queue pane at about 40% of the width', async ({ page }) => {
  await boot(page);
  const total = await width(page, '#main-content-split');
  const left = await width(page, '#pane-workspace');
  expect(left / total).toBeGreaterThan(0.39);
  expect(left / total).toBeLessThan(0.41);
});

test('dragging the Capture Studio handle resizes the panes and saves the split', async ({ page }) => {
  await boot(page);
  const before = await width(page, '#pane-workspace');
  await drag(page, '#capture-split-handle', 200, 0);
  const after = await width(page, '#pane-workspace');
  expect(after).toBeGreaterThan(before + 190);
  await expect.poll(async () => (await lastSavedSettings(page))?.capture_split_left_permille).toBeGreaterThan(450);
});

test('the Capture Studio split stops at the minimum widths', async ({ page }) => {
  await boot(page);
  await drag(page, '#capture-split-handle', -2000, 0);
  expect(await width(page, '#pane-workspace')).toBeGreaterThanOrEqual(379);
  await drag(page, '#capture-split-handle', 3000, 0);
  expect(await width(page, '#pane-details-config')).toBeGreaterThanOrEqual(519);
});

test('a saved Capture Studio split is restored on start', async ({ page }) => {
  await boot(page, { capture_split_left_permille: 550 });
  const total = await width(page, '#main-content-split');
  const left = await width(page, '#pane-workspace');
  expect(Math.abs(left / total - 0.55)).toBeLessThan(0.01);
});

test('a saved split too wide for a smaller window keeps the details pane at its minimum', async ({ page }) => {
  await boot(page, { capture_split_left_permille: 800 });
  await page.setViewportSize({ width: 1100, height: 900 });
  const total = await width(page, '#main-content-split');
  const left = await width(page, '#pane-workspace');
  const right = await page.locator('#pane-details-config').evaluate((el) => el.getBoundingClientRect().right);
  expect(left).toBeLessThanOrEqual(total - 530 + 1);
  expect(right).toBeLessThanOrEqual(total + 1);
});

test('at the smallest window the Studio tab scrolls sideways to its right edge (part of #2273)', async ({ page }) => {
  await boot(page);
  const area = page.locator('#main-content-split');
  expect(await area.evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
  await page.setViewportSize({ width: 800, height: 600 });
  await page.locator('#pane-details-config').hover({ position: { x: 100, y: 200 } });
  await page.mouse.wheel(2000, 0);
  await expect.poll(() => page.locator('#pane-details-config').evaluate((el) => Math.round(el.getBoundingClientRect().right))).toBeLessThanOrEqual(800);
});

test('an Explorer width saved in a wider window leaves the Analyzer its room in a smaller one (part of #2273)', async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 800 });
  await boot(page, { analyzer_explorer_width: 690 });
  await page.locator('[data-nav="demo-analyzer"]').click();
  expect(await width(page, '.analyzer-main-column')).toBeGreaterThanOrEqual(450);
});

test('double-clicking the Capture Studio handle goes back to the default split', async ({ page }) => {
  await boot(page, { capture_split_left_permille: 600 });
  await page.locator('#capture-split-handle').dblclick();
  const total = await width(page, '#main-content-split');
  const left = await width(page, '#pane-workspace');
  expect(Math.abs(left / total - 0.4)).toBeLessThan(0.01);
  await expect.poll(async () => (await lastSavedSettings(page))?.capture_split_left_permille).toBeNull();
});

test('the Capture Studio handle goes away with the queue pane on the Render and Configuration sub-tabs', async ({ page }) => {
  await boot(page);
  await page.locator('.capture-detail-subtab-btn[data-capture-subtab="configuration"]').click();
  await expect(page.locator('#capture-split-handle')).toBeHidden();
  await page.locator('.capture-detail-subtab-btn[data-capture-subtab="highlights"]').click();
  await expect(page.locator('#capture-split-handle')).toBeVisible();
});

test('dragging the Demo Analyzer handle resizes the Demos panel and saves its height', async ({ page }) => {
  await boot(page);
  await page.locator('[data-nav="demo-analyzer"]').click();
  await expect(page.locator('#analyzer-demos-resize-handle')).toBeVisible();
  const before = await height(page, '.analyzer-demos-panel');
  await drag(page, '#analyzer-demos-resize-handle', 0, 120);
  const after = await height(page, '.analyzer-demos-panel');
  expect(after).toBeGreaterThan(before + 110);
  await expect.poll(async () => (await lastSavedSettings(page))?.analyzer_demos_height_px).toBeGreaterThan(before + 110);
});

test('a saved Demos panel height is restored, and double-click resets it', async ({ page }) => {
  await boot(page, { analyzer_demos_height_px: 400 });
  await page.locator('[data-nav="demo-analyzer"]').click();
  expect(Math.round(await height(page, '.analyzer-demos-panel'))).toBe(400);
  await page.locator('#analyzer-demos-resize-handle').dblclick();
  expect(await height(page, '.analyzer-demos-panel')).toBeLessThanOrEqual(260);
  await expect.poll(async () => (await lastSavedSettings(page))?.analyzer_demos_height_px).toBeNull();
});
