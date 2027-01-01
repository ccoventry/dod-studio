// The Setup window (#599) in the real page with its real styles, at the
// smallest window Studio allows (tauri.conf.json's minWidth and minHeight), the
// one it opens at, and a page made lower still by Windows' text size: the step
// scrolls, and its footer never covers it.
import { test, expect, waitForBoot } from './fixtures.js';

// The longest usual first step: Steam's own install with its dod folder.
async function openFirstStep(page) {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ hl_path: 'C:/Steam/steamapps/common/Half-Life/hl.exe' }),
      diagnose_executable_paths: ({ paths }) => paths.map((p) => (p ? 'ok' : 'empty')),
      list_game_folders: () => ['dod', 'dod_movies'],
      game_folder_language_file: () => null,
    };
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#setup-modal')).toBeVisible();
  await page.locator('#setup-steps li').first().click();
  await expect(page.locator('#setup-hl-play-warning')).toHaveCount(1);
}

for (const size of [{ width: 800, height: 600 }, { width: 1200, height: 800 }, { width: 800, height: 420 }]) {
  test.describe(`${size.width}x${size.height}`, () => {
    test.use({ viewport: size });

    test("Setup's footer stays on screen and covers none of the step", async ({ page }) => {
      await openFirstStep(page);
      await expect(page.locator('#setup-hl-online-play')).toBeInViewport({ ratio: 1 });
      await expect(page.locator('#setup-skip-btn')).toBeInViewport({ ratio: 1 });
      await expect(page.locator('#setup-next-btn')).toBeInViewport({ ratio: 1 });
      const measured = await page.evaluate(() => {
        const content = document.querySelector('#setup-step-content');
        const footerTop = document.querySelector('#setup-skip-btn').closest('.setup-footer').getBoundingClientRect().top;
        const contentBottom = content.getBoundingClientRect().bottom;
        const dialog = content.closest('.modal-content');
        const dialogScrolls = dialog.scrollHeight > dialog.clientHeight;
        content.scrollTop = content.scrollHeight;
        return {
          footerTop,
          contentBottom,
          dialogScrolls,
          lastBottom: content.lastElementChild.getBoundingClientRect().bottom,
          clips: getComputedStyle(content).overflowY,
        };
      });
      expect(measured.clips).toBe('auto');
      expect(measured.dialogScrolls).toBe(false); // one scrollbar, the step's
      expect(measured.contentBottom).toBeLessThanOrEqual(measured.footerTop + 0.5);
      // Scrolled down, the step's last line ends above the footer.
      expect(measured.lastBottom).toBeLessThanOrEqual(measured.footerTop + 0.5);
    });
  });
}

test('another step starts at its top, and picking something on a step keeps the place', async ({ page }) => {
  await openFirstStep(page);
  const content = page.locator('#setup-step-content');
  // Low enough that every step scrolls, whatever its text.
  await content.evaluate((el) => { el.style.maxHeight = '60px'; el.scrollTop = 30; });
  const pickFolder = (name) => page.evaluate((folder) => {
    const select = document.querySelector('#setup-game-folder');
    select.value = folder;
    select.dispatchEvent(new Event('change'));
  }, name);
  await pickFolder('dod_movies');
  await expect(page.locator('#setup-hl-play-warning')).toHaveCount(0);
  expect(await content.evaluate((el) => el.scrollTop)).toBe(30);
  // A pick with a warning brings it into view.
  await pickFolder('dod');
  await expect(page.locator('#setup-hl-play-warning')).toBeInViewport();
  await page.locator('#setup-next-btn').click();
  await expect(page.locator('#setup-step-title')).toContainText('2.');
  expect(await content.evaluate((el) => el.scrollTop)).toBe(0);
  // Closed and opened again on the same step, it starts at the top too.
  await content.evaluate((el) => { el.scrollTop = 30; });
  await page.locator('#setup-skip-btn').click();
  await expect(page.locator('#setup-modal')).toBeHidden();
  await page.evaluate(() => document.querySelector('#setup-menu-btn').click());
  await expect(page.locator('#setup-modal')).toBeVisible();
  await expect(page.locator('#setup-step-title')).toContainText('2.');
  expect(await content.evaluate((el) => el.scrollTop)).toBe(0);
});
