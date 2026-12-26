// moved_demos_dialog.js — driven against tests/e2e/moved-demos-dialog.html.
// Pins its keyboard (part of #2273): Tab stays inside the list while it is
// open, the focus goes back to what opened it, and the explanation is read
// out with the title.
import { test, expect } from './fixtures.js';

async function openList(page) {
  await page.goto('/tests/e2e/moved-demos-dialog.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.locator('#open-btn').focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('#moved-demos-modal')).toBeVisible();
}

test('the explanation describes the dialog', async ({ page }) => {
  await openList(page);
  const dialog = page.locator('#moved-demos-modal');
  await expect(dialog).toHaveAttribute('aria-describedby', 'moved-demos-message');
  await expect(page.locator('#moved-demos-message')).toHaveText('These demos were found in another folder.');
});

test('Tab goes round the tick boxes and buttons without reaching the page', async ({ page }) => {
  await openList(page);
  await expect(page.locator('#moved-demos-use-btn')).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.locator('#moved-demos-cancel-btn')).toBeFocused();
  await page.keyboard.press('Tab');
  // The "All" box comes first.
  await expect(page.locator('#moved-demos-modal .moved-demos-all input')).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.locator('#moved-demos-modal .moved-demos-list input').first()).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.press('Shift+Tab');
  await expect(page.locator('#moved-demos-cancel-btn')).toBeFocused();
});

test('the focus goes back to what opened it, by Esc or a button', async ({ page }) => {
  await openList(page);
  await page.keyboard.press('Escape');
  await expect(page.locator('#moved-demos-modal')).toHaveCount(0);
  await expect(page.locator('#result')).toHaveText('[]');
  await expect(page.locator('#open-btn')).toBeFocused();

  await page.locator('#open-btn').click();
  await page.locator('#moved-demos-use-btn').click();
  await expect(page.locator('#result')).toHaveText('[0,1]');
  await expect(page.locator('#open-btn')).toBeFocused();
});

test('a disabled opener gets the focus back once it is enabled again (#2420)', async ({ page }) => {
  await page.goto('/tests/e2e/moved-demos-dialog.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.locator('#look-btn').click();
  await expect(page.locator('#moved-demos-modal')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('#result')).toHaveText('[]');
  await expect(page.locator('#look-btn')).toBeDisabled();
  await page.evaluate(() => window.__endLook());
  await expect(page.locator('#look-btn')).toBeFocused();
});

test('the focus goes to returnTo when the opener has gone (#2420)', async ({ page }) => {
  await page.goto('/tests/e2e/moved-demos-dialog.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.locator('#look-btn').click();
  await expect(page.locator('#moved-demos-modal')).toBeVisible();
  await page.locator('#moved-demos-cancel-btn').click();
  await page.evaluate(() => window.__removeLook());
  await expect(page.locator('#fallback-btn')).toBeFocused();
});
