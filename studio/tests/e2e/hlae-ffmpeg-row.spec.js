// Configuration's "HLAE's FFmpeg" row re-checks when the Half-Life path
// changes: a relative Path= in HLAE's ffmpeg.ini is resolved against hl.exe's
// folder (#1622).
import { test, expect, waitForBoot } from './fixtures.js';

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({
        hlae_path: 'C:/HLAE/HLAE.exe',
        hl_path: 'C:/Games/Half-Life/hl.exe',
      }),
      check_hlae_ffmpeg: () => null,
    };
  });
});

test('changing the Half-Life path checks the HLAE FFmpeg row again with the new path (#1622)', async ({ page }) => {
  await page.goto('/index.html');
  await waitForBoot(page);
  const checks = () => page.evaluate(() => window.__mockInvocations
    .filter((c) => c.cmd === 'check_hlae_ffmpeg')
    .map((c) => c.args.hlPath));
  await expect.poll(checks).toContain('C:/Games/Half-Life/hl.exe');
  await page.evaluate(() => {
    const input = document.querySelector('#hl-path-input');
    input.value = 'D:/Other/hl.exe';
    input.dispatchEvent(new Event('change'));
  });
  await expect.poll(checks).toContain('D:/Other/hl.exe');
});
