// Highlight Details' damaged-demo warning (#1668) -- driven against
// tests/e2e/detail-damage-warning.html. See tests/e2e/README.md.
import { test, expect } from './fixtures.js';

test.beforeEach(async ({ page }) => {
  await page.goto('/tests/e2e/detail-damage-warning.html');
  await page.waitForFunction(() => window.__harnessReady === true);
});

const warning = (page) => page.locator('#detail-streaks-container .detail-damage-warning');
const show = (page, name) => page.evaluate((n) => window.__show(n), name);

test('a whole demo shows no warning', async ({ page }) => {
  await show(page, 'whole');
  await expect(warning(page)).toHaveCount(0);
  await expect(page.locator('#detail-streaks-table')).toBeVisible();
});

test('a damaged demo says where, above the list, with a Repair that repairs it', async ({ page }) => {
  await show(page, 'broken');
  await expect(warning(page)).toContainText("Damaged at 5:00: highlights after this aren't listed. Repair to see them.");
  const above = await page.evaluate(() => {
    const w = document.querySelector('.detail-damage-warning');
    const t = document.querySelector('#detail-streaks-table');
    return !!(w.compareDocumentPosition(t) & Node.DOCUMENT_POSITION_FOLLOWING);
  });
  expect(above).toBe(true);
  await warning(page).locator('.damaged-repair-btn', { hasText: /^Repair$/ }).click();
  await expect.poll(() => page.evaluate(() => window.__repaired)).toEqual(['broken.dem']);
});

test('a highlight whose post-roll reaches the damage is counted', async ({ page }) => {
  await show(page, 'broken');
  await expect(warning(page).locator('.detail-damage-afterroll'))
    .toHaveText('1 highlight ends within the 2 s post-roll of the damage: its capture can run into it and stop short. Repair first.');
  await page.fill('#config-post-roll', '0');
  await show(page, 'broken');
  await expect(warning(page).locator('.detail-damage-afterroll')).toHaveCount(0);
});

test('a damaged demo with no highlights still warns', async ({ page }) => {
  await show(page, 'empty');
  await expect(warning(page)).toContainText('Damaged at 0:20');
  await expect(page.locator('#detail-streaks-container')).toContainText('No highlights detected in this demo.');
});

test('a group names the damaged part and repairs that one', async ({ page }) => {
  await show(page, 'half2');
  await expect(warning(page).locator('.detail-damage-line')).toHaveCount(1);
  await expect(warning(page)).toContainText("half2.dem is damaged at 2:05: highlights after this aren't listed. Repair to see them.");
  await warning(page).locator('.damaged-repair-btn', { hasText: /^Repair$/ }).click();
  await expect.poll(() => page.evaluate(() => window.__repaired)).toEqual(['half2.dem']);
});
