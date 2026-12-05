// The tracked-work prompt (Clear All / Clear Selected / remove a tracked demo)
// says which project Save Session First writes (#1747) -- driven against
// tests/e2e/clear-all-save-line.html. See tests/e2e/README.md.
import { test, expect } from './fixtures.js';

test.beforeEach(async ({ page }) => {
  await page.goto('/tests/e2e/clear-all-save-line.html');
  await page.waitForFunction(() => window.__harnessReady === true);
});

test('the prompt names the project Save Session First writes', async ({ page }) => {
  await page.evaluate(() => window.__ask());
  await expect(page.locator('#clear-all-modal')).toBeVisible();
  await expect(page.locator('#clear-all-target')).toHaveText('Save writes to monday.dodstudio.');
  await page.locator('#clear-all-cancel-btn').click();
  expect(await page.evaluate(() => window.__answer)).toBe(false);
});

test('the prompt says there is no project yet, and follows the session each time it opens', async ({ page }) => {
  await page.evaluate(() => { window.__line = "This session isn't saved to a project yet, so Save will ask where to put it."; window.__ask(); });
  await expect(page.locator('#clear-all-target')).toContainText("isn't saved to a project yet");
  await page.locator('#clear-all-cancel-btn').click();
  await page.evaluate(() => { window.__line = 'Save writes to other.dodstudio.'; window.__ask(); });
  await expect(page.locator('#clear-all-target')).toHaveText('Save writes to other.dodstudio.');
});
