// Help's two online pages (help_links.js, #1014) in the real app shell: each item
// opens its wiki page in the browser, by a click or its letter.
import { test, expect, waitForBoot } from './fixtures.js';

async function boot(page, { refused = false } = {}) {
  await page.addInitScript((noBrowser) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [], target_drives: ['E:/caps'] }),
      ...(noBrowser && { 'plugin:opener|open_url': () => Promise.reject('no browser') }),
    };
  }, refused);
  await page.goto('/index.html');
  await waitForBoot(page);
}

const opened = (page) => page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'plugin:opener|open_url').map((c) => c.args.url));

test('Guide and the console commands open their wiki pages', async ({ page }) => {
  await boot(page);
  await page.locator('#help-menu-btn').click();
  await page.locator('#guide-menu-btn').click();
  await expect.poll(() => opened(page)).toEqual(['https://github.com/ccoventry/dod-studio/wiki/Guide']);
  await page.keyboard.press('Alt+h');
  await page.keyboard.press('i');
  await expect.poll(() => opened(page)).toEqual([
    'https://github.com/ccoventry/dod-studio/wiki/Guide',
    'https://github.com/ccoventry/dod-studio/wiki/Commands',
  ]);
  const logged = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'log_frontend_event').map((c) => c.args.message));
  expect(logged).toContain('Help: opened https://github.com/ccoventry/dod-studio/wiki/Guide in the browser.');
});

test('a page that does not open says so, with its address', async ({ page }) => {
  await boot(page, { refused: true });
  await page.locator('#help-menu-btn').click();
  await page.locator('#guide-menu-btn').click();
  await expect(page.locator('#toast-container')).toContainText('could not be opened in your browser: no browser. Its address is https://github.com/ccoventry/dod-studio/wiki/Guide');
  // It stays until it is closed, so there is time to copy the address.
  await expect(page.locator('#toast-container .toast-close')).toBeVisible();
});
