// A file opened from Explorer that another Studio window didn't take opens in
// a window of its own, which says why (#2080), in the real app shell.
import { test, expect, waitForBoot } from './fixtures.js';

const TEXT = "Your other DoD Studio window couldn't take this file";

async function boot(page, openedBeside) {
  await page.addInitScript((beside) => {
    window.__mockInvokeHandlers = { take_opened_beside: () => beside };
  }, openedBeside);
  await page.goto('/index.html');
  await waitForBoot(page);
}

test('a window opened beside another says why, until its message is closed', async ({ page }) => {
  await boot(page, true);
  const toast = page.locator('#toast-container .toast', { hasText: TEXT });
  await expect(toast).toBeVisible();
  await toast.locator('.toast-close').click();
  await expect(toast).toHaveCount(0);
});

test('any other window says nothing about a second one', async ({ page }) => {
  await boot(page, false);
  await expect(page.locator('#toast-container .toast', { hasText: TEXT })).toHaveCount(0);
});
