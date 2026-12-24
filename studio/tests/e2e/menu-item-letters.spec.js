// An open menu's items are picked by their first letter (#2060): the real app
// shell, with two recent sessions in File → Open Recent.
import { test, expect, waitForBoot } from './fixtures.js';

const GIB = 1024 ** 3;

test.beforeEach(async ({ page }) => {
  await page.addInitScript((gib) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({
        setup_dismissed: true, pinned_folders: [], target_drives: [], render_export_dirs: [],
        recent_projects: ['D:/projects/monday.dodstudio', 'D:/projects/old/tuesday.dodstudio'],
      }),
      calculate_export_pool_space: () => 10 * gib,
      system_memory_bytes: () => 16 * gib,
      files_exist: ({ paths }) => paths.map(() => true),
      scan_demo_folders: () => [],
    };
  }, GIB);
  await page.goto('/index.html');
  await waitForBoot(page);
});

/** Whether the first letter of `selector`'s label is underlined. */
const underlined = (page, selector) => page.evaluate((sel) => {
  const label = document.querySelector(`${sel} > .menu-label`);
  return getComputedStyle(label, '::first-letter').textDecorationLine.includes('underline');
}, selector);

test('Alt + H then A opens About, and the letters show while the keys opened the menu', async ({ page }) => {
  await page.keyboard.press('Alt+h');
  const help = page.locator('.menu-dropdown[data-menu="help"]');
  await expect(help).toHaveClass(/open/);
  expect(await underlined(page, '#about-menu-btn')).toBe(true);
  await page.keyboard.press('a');
  await expect(help).not.toHaveClass(/open/);
  await expect(page.locator('#about-modal')).toBeVisible();
});

test('a menu opened by a click takes the letters too, without underlining them', async ({ page }) => {
  await page.locator('#help-menu-btn').click();
  const help = page.locator('.menu-dropdown[data-menu="help"]');
  await expect(help).toHaveClass(/open/);
  expect(await underlined(page, '#about-menu-btn')).toBe(false);
  await page.keyboard.press('a');
  await expect(page.locator('#about-modal')).toBeVisible();
});

test('O opens Open Recent with its rows numbered, Esc goes back to File, a second Esc closes it', async ({ page }) => {
  await page.keyboard.press('Alt+f');
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  await page.keyboard.press('o');
  const rows = page.locator('#recent-projects-panel .recent-project-item');
  await expect(page.locator('#recent-projects-panel')).toBeVisible();
  await expect(rows.nth(0).locator('.recent-project-number')).toHaveText('1');
  await expect(rows.nth(1).locator('.recent-project-number')).toHaveText('2');
  await expect(rows.nth(0)).toBeFocused();

  await page.keyboard.press('Escape');
  await expect(file).toHaveClass(/open/);
  await expect(page.locator('#recent-projects-panel')).toBeHidden();
  await expect(page.locator('#recent-projects-menu')).toBeFocused();

  await page.keyboard.press('Escape');
  await expect(file).not.toHaveClass(/open/);
});

test("a letter no item starts, and a greyed item's letter, leave the menu open and do nothing", async ({ page }) => {
  await page.keyboard.press('Alt+f');
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  await page.keyboard.press('x');
  await expect(file).toHaveClass(/open/);

  await page.locator('#load-project-btn').evaluate((b) => { b.disabled = true; });
  await page.keyboard.press('l');
  await expect(file).toHaveClass(/open/);
  const opened = await page.evaluate(() => window.__mockInvocations.some((c) => c.cmd === 'plugin:dialog|open'));
  expect(opened).toBe(false);
});
