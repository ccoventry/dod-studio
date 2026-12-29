// A Width and Height the screen doesn't list: the game would capture 640x480
// without a word, so the field and the line above Start say so. Start stays on.
import { test, expect, waitForBoot } from './fixtures.js';

const picked = { targetDrives: ['E:/caps'], currentScannedDemos: [{ streaks: [{ selected: true }] }] };
const guard = (page) => page.evaluate((state) => import('/src/capture_pane.js').then((m) => m.refreshLaunchGuard(state)), picked);

test('warns of a size the game does not have, without blocking Start', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ capture_mode: 'frame_sequence', target_drives: ['E:/caps'], resolution_width: 854, resolution_height: 480 }),
      calculate_export_pool_space: () => 500e9,
      system_memory_bytes: () => 16 * 1024 ** 3,
      game_sizes: () => [[640, 480], [800, 600], [1280, 720]],
    };
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => {
    document.querySelector('#hl-path-input').value = 'C:/Games/Half-Life/hl.exe';
    document.querySelector('#hlae-path-input').value = 'C:/HLAE/HLAE.exe';
  });
  const width = page.locator('#config-res-width');
  const banner = page.locator('#disk-space-warning-banner');

  expect((await guard(page)).blocked).toBe(false);
  await expect(page.locator('#start-capture-btn')).toBeEnabled();
  await expect(banner).toContainText('no 854x480');
  await expect(page.locator('.field-error-line[data-for-field="config-res-width"]')).toContainText('640x480');

  await page.evaluate(() => {
    document.querySelector('#config-res-width').value = '1280';
    document.querySelector('#config-res-height').value = '720';
  });
  await guard(page);
  await expect(banner).not.toContainText('1280x720');
  await expect(width).not.toHaveAttribute('aria-invalid', 'true');
});
