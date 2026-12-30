// A Width and Height the screen doesn't list: the game would capture 640x480
// without a word, so a line under them and the one above Start say so. Start
// stays on.
import { test, expect, waitForBoot } from './fixtures.js';

const guard = (page, targetDrives = ['E:/caps']) => page.evaluate(
  (state) => import('/src/capture_pane.js').then((m) => m.refreshLaunchGuard(state)),
  { targetDrives, currentScannedDemos: [{ streaks: [{ selected: true }] }] },
);

async function boot(page, settings) {
  await page.addInitScript((s) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, capture_mode: 'frame_sequence', target_drives: ['E:/caps'], ...s }),
      calculate_export_pool_space: () => 500e9,
      system_memory_bytes: () => 16 * 1024 ** 3,
      diagnose_capture_output_paths: ({ paths }) => paths.map((path) => ({ path, usable: path !== 'Q:/gone', status: path === 'Q:/gone' ? 'not_found' : 'ok' })),
      game_sizes: () => [[640, 480], [800, 600], [1280, 720]],
    };
  }, settings);
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => {
    document.querySelector('#hl-path-input').value = 'C:/Games/Half-Life/hl.exe';
    document.querySelector('#hlae-path-input').value = 'C:/HLAE/HLAE.exe';
  });
}

const banner = (page) => page.locator('#disk-space-warning-banner');
const note = (page) => page.locator('#config-game-size-note');

test('warns of a saved size the game does not have, without blocking Start', async ({ page }) => {
  await boot(page, { resolution_width: 854, resolution_height: 480 });
  expect((await guard(page)).blocked).toBe(false);
  await expect(page.locator('#start-capture-btn')).toBeEnabled();
  await expect(banner(page)).toContainText('no 854x480');
  await expect(note(page)).toContainText('640x480');

  // Ahead of the line on a folder that is left out of the batch.
  await guard(page, ['E:/caps', 'Q:/gone']);
  await expect(banner(page)).toContainText('no 854x480');
});

test('says nothing while a size is typed, and clears once the game has it', async ({ page }) => {
  await boot(page, { resolution_width: 1280, resolution_height: 720 });
  await page.locator('[data-capture-subtab="configuration"]').click();
  await page.locator('.config-tab-btn[data-tab="tab-output-format"]').click();
  const width = page.locator('#config-res-width');
  const height = page.locator('#config-res-height');
  const top = (await height.boundingBox()).y;

  await width.fill('854');
  await guard(page);
  await expect(note(page)).toBeHidden();
  await height.fill('480');
  await guard(page);
  await expect(note(page)).toBeHidden();
  await height.blur();
  await expect(note(page)).toContainText('no 854x480');
  await expect(width).toHaveAttribute('aria-invalid', 'true');
  await expect(height).toHaveAttribute('aria-invalid', 'true');
  expect((await height.boundingBox()).y).toBe(top);

  await width.fill('1280');
  await height.fill('720');
  await height.blur();
  await expect(note(page)).toBeHidden();
  await expect(width).not.toHaveAttribute('aria-invalid', 'true');
});
