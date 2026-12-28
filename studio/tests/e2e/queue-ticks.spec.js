// queue_state.js: the Master Queue's ticks through a swap of its list (a
// Split, a Repair, a Clear), on the real queue and the real tick boxes of
// tests/e2e/master-pane.html. See tests/e2e/README.md.
import { test, expect } from './fixtures.js';

test.beforeEach(async ({ page }) => {
  await page.goto('/tests/e2e/master-pane.html');
  await page.waitForFunction(() => window.__harnessReady === true);
});

const row = (page, name) => page.locator('#master-demo-table-body tr', { hasText: name });
const box = (page, name) => row(page, name).locator('input[type="checkbox"]');
const selectAll = (page) => page.locator('#master-select-all-cb');
const isPartial = (page) => selectAll(page).evaluate((cb) => cb.indeterminate && !cb.checked);
const checked = (page) => page.evaluate(() => window.__checked().sort());

test("a Split or Repair of one demo keeps the others' ticks, with Select All partly ticked", async ({ page }) => {
  await box(page, 'here.dem').check();
  await box(page, 'moved.dem').check();
  await page.evaluate(() => window.__swap('gone.dem', 'gone_repaired.dem'));
  await expect(row(page, 'gone_repaired.dem')).toHaveCount(1);
  await expect(box(page, 'here.dem')).toBeChecked();
  await expect(box(page, 'moved.dem')).toBeChecked();
  await expect(box(page, 'gone_repaired.dem')).not.toBeChecked();
  expect(await isPartial(page)).toBe(true);
  await expect(page.locator('#clear-selected-btn')).toBeEnabled();
});

test('a demo that leaves the queue takes its own tick with it', async ({ page }) => {
  await box(page, 'moved.dem').check();
  await box(page, 'gone.dem').check();
  await page.evaluate(() => window.__swap('gone.dem', 'gone_repaired.dem'));
  await expect(row(page, 'gone_repaired.dem')).toHaveCount(1);
  expect(await checked(page)).toEqual(['C:\\demos\\moved.dem']);
});

test('Clear All keeps the tick of a demo the search hides', async ({ page }) => {
  await box(page, 'moved.dem').check();
  await page.fill('#demo-search-input', 'gone');
  await expect(row(page, 'moved.dem')).toHaveCount(0);
  await page.locator('#clear-all-btn').click();
  await page.locator('#themed-confirm-ok-btn').click();
  await expect(row(page, 'gone.dem')).toHaveCount(0);
  await page.fill('#demo-search-input', '');
  await expect(box(page, 'moved.dem')).toBeChecked();
  await expect(box(page, 'here.dem')).not.toBeChecked();
  expect(await page.evaluate(() => window.__names())).toEqual(['here.dem', 'moved.dem']);
});
