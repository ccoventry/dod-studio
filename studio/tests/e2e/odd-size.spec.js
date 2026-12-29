// Most codecs can't render clips of an odd Width or Height (853x480): Start is
// off, with the reason at the field.
import { test, expect, waitForBoot } from './fixtures.js';

const picked = { targetDrives: ['E:/caps'], currentScannedDemos: [{ streaks: [{ selected: true }] }] };
const guard = (page) => page.evaluate((state) => import('/src/capture_pane.js').then((m) => m.refreshLaunchGuard(state)), picked);

async function boot(page, settings) {
  await page.addInitScript((s) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ capture_mode: 'frame_sequence', target_drives: ['E:/caps'], ...s }),
      calculate_export_pool_space: () => 500e9,
      system_memory_bytes: () => 16 * 1024 ** 3,
    };
  }, settings);
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => {
    document.querySelector('#hl-path-input').value = 'C:/Games/Half-Life/hl.exe';
    document.querySelector('#hlae-path-input').value = 'C:/HLAE/HLAE.exe';
  });
}

test('a saved odd Width loads as it was, and Start waits for an even one', async ({ page }) => {
  await boot(page, { resolution_width: 853, resolution_height: 480 });
  const width = page.locator('#config-res-width');
  await expect(width).toHaveValue('853');
  const odd = await guard(page);
  expect([odd.oddSize, odd.blocked]).toEqual([true, true]);
  await expect(page.locator('#start-capture-btn')).toBeDisabled();
  await expect(page.locator('#disk-space-warning-banner')).toContainText('must be even numbers');
  await expect(width).toHaveAttribute('aria-invalid', 'true');
  await expect(page.locator('.field-error-line[data-for-field="config-res-width"]')).toContainText('852 or 854');
  await expect(page.locator('#config-res-height')).not.toHaveAttribute('aria-invalid', 'true');

  await width.evaluate((el) => { el.value = '854'; el.dispatchEvent(new Event('input', { bubbles: true })); });
  expect((await guard(page)).oddSize).toBe(false);
  await expect(page.locator('#disk-space-warning-banner')).not.toContainText('must be even numbers');
  await expect(width).not.toHaveAttribute('aria-invalid', 'true');
});

test('a slow folder check started at the odd size ends without bringing its mark back', async ({ page }) => {
  await boot(page, { resolution_width: 853, resolution_height: 480 });
  const after = await page.evaluate(async (state) => {
    const { refreshLaunchGuard } = await import('/src/capture_pane.js');
    let answer;
    window.__mockInvokeHandlers.calculate_export_pool_space = () => new Promise((resolve) => { answer = () => resolve(500e9); });
    const slow = refreshLaunchGuard(state);
    window.__mockInvokeHandlers.calculate_export_pool_space = () => 500e9;
    const width = document.querySelector('#config-res-width');
    width.value = '854';
    await refreshLaunchGuard(state);
    answer();
    await slow;
    return {
      startOff: document.querySelector('#start-capture-btn').disabled,
      marked: width.hasAttribute('aria-invalid'),
      banner: document.querySelector('#disk-space-warning-banner').textContent,
    };
  }, picked);
  expect(after).toMatchObject({ startOff: false, marked: false });
  expect(after.banner).not.toContain('must be even numbers');
});

test("Watch in Game's settings, which take any size, leave the size mark as it is", async ({ page }) => {
  await boot(page, { resolution_width: 853, resolution_height: 480 });
  const width = page.locator('#config-res-width');
  const watchSettings = () => page.evaluate(() => import('/src/capture_pane.js').then((m) => m.batchSettingsPayload({ targetDrives: ['E:/caps'] })));
  await expect(width).not.toHaveAttribute('aria-invalid', 'true');
  await watchSettings();
  await expect(width).not.toHaveAttribute('aria-invalid', 'true');
  await guard(page);
  await watchSettings();
  await expect(width).toHaveAttribute('aria-invalid', 'true');
});

test('AGR mode, which records no picture, takes an odd size', async ({ page }) => {
  await boot(page, { capture_mode: 'agr', agr_fps: 30, resolution_width: 853, resolution_height: 480 });
  expect((await guard(page)).oddSize).toBe(false);
  await expect(page.locator('#config-res-width')).not.toHaveAttribute('aria-invalid', 'true');
});
