// Capture Codec's HEVC (NVENC) (#1863): what the Output Format tab and the
// summary strip say about it. Boots the real
// app shell in Video mode.
import { test, expect, waitForBoot } from './fixtures.js';

async function boot(page, settings = {}) {
  await page.addInitScript((s) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({
        capture_mode: 'direct_to_video', ffmpeg_capture_codec: 'utvideo', capture_fps: 300,
        resolution_width: 2560, resolution_height: 1440, finish_clips_after_batch: false,
        target_drives: ['E:/caps'], render_export_dirs: ['E:/out'], ...s,
      }),
      calculate_export_pool_space: () => 500e9,
      system_memory_bytes: () => 16 * 1024 ** 3,
      render_ffmpeg_found: () => true,
    };
  }, settings);
  await page.goto('/index.html');
  await waitForBoot(page);
}

/** Configuration, on the Output Format tab. */
async function openOutputFormat(page) {
  await page.evaluate(() => import('/src/capture_summary_ui.js')
    .then((m) => m.openSetting('tab-output-format', '#config-capture-codec')));
  await expect(page.locator('#config-capture-codec')).toBeVisible();
}

test('picking HEVC (NVENC) says what it means, and the strip that nothing is rendered', async ({ page }) => {
  await boot(page);
  await openOutputFormat(page);
  const codec = page.locator('#config-capture-codec');
  const nvencHint = page.locator('#capture-codec-nvenc-hint');
  const losslessHint = page.locator('#capture-codec-lossless-hint');
  await expect(codec).toHaveValue('utvideo');
  await expect(nvencHint).toBeHidden();
  await expect(losslessHint).toBeVisible();

  await codec.selectOption('hevc_nvenc');
  await expect(nvencHint).toContainText('Clips come out finished');
  await expect(losslessHint).toBeHidden();
  await expect(page.locator('#capture-summary-strip')).toContainText('add the sound, no render');

  await codec.selectOption('ffv1');
  await expect(nvencHint).toBeHidden();
  await expect(losslessHint).toBeVisible();
});

test('a saved HEVC (NVENC) comes back with its hint', async ({ page }) => {
  await boot(page, { ffmpeg_capture_codec: 'hevc_nvenc' });
  await openOutputFormat(page);
  await expect(page.locator('#config-capture-codec')).toHaveValue('hevc_nvenc');
  await expect(page.locator('#capture-codec-nvenc-hint')).toBeVisible();
});

test('separate HUD keeps the usual finish', async ({ page }) => {
  await boot(page, { ffmpeg_capture_codec: 'hevc_nvenc', init_commands: ['mirv_movie_separate_hud 1'] });
  await openOutputFormat(page);
  await expect(page.locator('#capture-summary-strip')).toContainText('Finish: off');
});
