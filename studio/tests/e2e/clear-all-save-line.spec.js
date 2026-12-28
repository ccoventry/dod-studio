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

// The PC test that found this pressed Tab, Tab, Enter over a tracked demo's
// Remove: the keys reached Start Game behind the question.
test('the keyboard stays in the prompt, and goes back to the button that opened it', async ({ page }) => {
  await page.locator('#opener').focus();
  await page.keyboard.press('Enter');
  await page.keyboard.press('Enter');
  expect(await page.evaluate(() => window.__pressed)).toEqual({ opener: 1, behind: 0 });
  await page.keyboard.press('Tab');
  await expect(page.locator('#clear-all-save-first-btn')).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(page.locator('#clear-all-cancel-btn')).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.locator('#clear-all-modal')).toBeHidden();
  expect(await page.evaluate(() => window.__answer)).toBe(false);
  await expect(page.locator('#opener')).toBeFocused();
  expect(await page.evaluate(() => window.__pressed)).toEqual({ opener: 1, behind: 0 });
});

test('the prompt is drawn over the window that asked it', async ({ page }) => {
  // As the Needs attention window: open, and declared after the prompt.
  await page.evaluate(() => {
    const over = document.createElement('div');
    over.id = 'queue-attention-modal';
    over.className = 'modal';
    over.style.display = 'flex';
    document.body.append(over);
    window.__ask();
  });
  await page.locator('#clear-all-cancel-btn').click();
  expect(await page.evaluate(() => window.__answer)).toBe(false);
});

// Needs attention's Remove on a demo with work asks this; the PC test found
// Esc did nothing there (#2418).
test('Esc answers the prompt as Cancel, gives the focus back, and leaves the window beneath alone', async ({ page }) => {
  await page.evaluate(() => {
    const beneath = document.createElement('div');
    beneath.id = 'queue-attention-modal';
    beneath.className = 'modal';
    beneath.style.display = 'flex';
    document.body.append(beneath);
    window.__beneathHeard = 0;
    document.addEventListener('keydown', (e) => { if (e.key === 'Escape') window.__beneathHeard += 1; });
  });
  await page.locator('#opener').focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('#clear-all-modal')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('#clear-all-modal')).toBeHidden();
  expect(await page.evaluate(async () => window.__answer)).toBe(false);
  await expect(page.locator('#opener')).toBeFocused();
  expect(await page.evaluate(() => window.__beneathHeard)).toBe(0);
});
