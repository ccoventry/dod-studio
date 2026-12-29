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

test('with no FFmpeg Override Path set, the row does not say the override isn\'t FFmpeg', async ({ page }) => {
  // Added after beforeEach's script, so this reply wins: HLAE is pointed at an
  // FFmpeg, and PATH has none for Render Studio.
  await page.addInitScript(() => {
    window.__mockInvokeHandlers.check_hlae_ffmpeg = () => ({
      state: { state: 'linked', ini: 'C:/HLAE/ffmpeg/ffmpeg.ini', target: 'C:/tools/ffmpeg.exe', target_exists: true, ours: true },
      usable: true,
      can_link: true,
      app_ffmpeg: null,
      agrees_with_app: null,
      app_ffmpeg_problem: 'no ffmpeg.exe was found on PATH, and no override is set',
      missing_hook_dll: null,
    });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  const row = page.locator('#hlae-ffmpeg-status');
  await expect(row).toContainText('Pointed at C:/tools/ffmpeg.exe.');
  await expect(row).toContainText('Render Studio has no FFmpeg');
  await expect(row).not.toContainText("isn't FFmpeg");
  // Pointing HLAE at an FFmpeg Render Studio doesn't have could only fail (part of #2273).
  await expect(page.locator('#hlae-ffmpeg-link-btn')).toBeHidden();
});

test('a bare ffmpeg in the FFmpeg Override Path is the one on PATH, so no file is missed there', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers.diagnose_executable_paths = ({ paths }) => paths
      .map((path) => (path.toLowerCase().includes('ffmpeg') ? 'not_found' : 'ok'));
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  const warning = page.locator('#ffmpeg-path-warning');
  const type = (text) => page.evaluate((value) => {
    const input = document.querySelector('#ffmpeg-override-path-input');
    input.value = value;
    input.dispatchEvent(new Event('change'));
  }, text);
  // A path with no file shows the warning first, so the next check is a change.
  for (const text of ['ffmpeg', ' FFmpeg ']) {
    await type('Z:/gone/ffmpeg.exe');
    await expect(warning).toHaveText("There's no file at this path — check it for a typo.");
    await type(text);
    await expect(warning).toHaveText('');
  }
});
