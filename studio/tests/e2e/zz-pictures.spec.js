// TEMPORARY, dropped before the review ends: prints pictures of the demos menu
// to the job log as SHOT lines.
import { test, waitForBoot } from './fixtures.js';

async function shot(page, name) {
  const jpeg = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
  const parts = jpeg.match(/.{1,3000}/g);
  parts.forEach((part, i) => console.log(`SHOT ${name} ${i + 1}/${parts.length} ${part}`));
}

test('picture of the demos menu', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.addInitScript(() => {
    const gap = (path, mb, secs) => ({ path: `D:\\demos\\${path}`, size_bytes: mb * 1048576, first_hole: { after_secs: secs, byte_offset: 10, bytes_unread: 20 }, repaired: null });
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, new_ui: true }),
      hook_dll_override_allowed: () => true,
      find_damaged_demos_cmd: () => [gap('2026-11-02_scrim_flash.dem', 84, 639), gap('2026-10-30_pug_avalanche.dem', 61, 1204), gap('2026-09-14_match_kalt.dem', 92, 310)],
      find_protocol47_demos_cmd: () => ({ old: [], converted: [] }),
    };
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => document.querySelector('.nav-tab-btn[data-nav="demo-auditor"]').click());
  await page.locator('#audit-target-folder-input').fill('D:\\demos');
  await page.evaluate(() => document.querySelector('[data-auditor-tab="repair"]').click());
  await page.locator('#repair-find-btn').click();
  await page.locator('#repair-body .repair-name').nth(1).click({ button: 'right' });
  await page.locator('.context-menu-item').nth(1).hover();
  await shot(page, 'demos-menu');
});
