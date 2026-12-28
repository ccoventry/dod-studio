// Each Capture Output row shows whether its folder is usable (#25), on the
// real app shell with the diagnose command mocked.
import { test, expect, waitForBoot } from './fixtures.js';

test('each Capture Output row shows its own status and rechecks on a change', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ target_drives: ['E:/caps', 'Q:/gone', 'E:/new'] }),
      calculate_export_pool_space: () => 10 * 1024 ** 3,
      diagnose_capture_output_paths: (args) => args.paths.map((path) => ({
        path,
        status: path === 'E:/caps' ? 'ok' : 'not_found',
        usable: !path.startsWith('Q:'),
      })),
    };
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  const chips = () => page.locator('#target-drive-list .output-row-status');
  await expect(chips()).toHaveText(['Found', "Drive can't be used", 'Will be created']);
  // Adding a folder checks it too.
  await page.evaluate(() => { document.querySelector('#drive-path-input').value = 'Q:/other'; });
  await page.evaluate(() => document.querySelector('#add-drive-btn').click());
  await expect(chips()).toHaveText(['Found', "Drive can't be used", 'Will be created', "Drive can't be used"]);
});

test('a bad path gets its own red row and a line saying what is wrong', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ target_drives: ['E:/caps', 'relative/dir'] }),
      calculate_export_pool_space: () => 10 * 1024 ** 3,
      diagnose_capture_output_paths: (args) => args.paths.map((path) => ({
        path,
        status: path === 'E:/caps' ? 'ok' : 'not_absolute',
        usable: path === 'E:/caps',
      })),
    };
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  const rows = page.locator('#target-drive-list .list-editor-row');
  await expect(rows.nth(1)).toHaveClass(/output-row-invalid/);
  await expect(rows.nth(1).locator('.output-row-detail')).toContainText('drive letter');
  await expect(rows.nth(0)).not.toHaveClass(/output-row-invalid/);
  await expect(rows.nth(0).locator('.output-row-detail')).toBeHidden();
});
