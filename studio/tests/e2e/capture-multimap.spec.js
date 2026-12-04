// Start Capture Batch with a highlight picked in a demo that recorded more
// than one map (#217): the batch starts like any other, on the demo's first
// map, with no question and no split, and the activity log says so.
import { test, expect } from './fixtures.js';

test('a pick in a multi-map demo starts the batch without asking, and the log says the first map is used', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      calculate_export_pool_space: () => 500e9,
      diagnose_capture_output_paths: () => [],
      steam_state: () => 'ready',
    };
  });
  await page.goto('/tests/e2e/capture-multimap.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await expect(page.locator('#start-capture-btn')).toBeEnabled();

  await page.click('#start-capture-btn');
  await page.waitForFunction(() => window.__mockInvocations.some((c) => c.cmd === 'start_capture_batch'));

  await expect(page.locator('#themed-confirm-modal')).toHaveCount(0);
  const calls = await page.evaluate(() => window.__mockInvocations.map((c) => c.cmd));
  expect(calls).not.toContain('split_demo_auto');
  const log = await page.evaluate(() => window.__mockInvocations
    .filter((c) => c.cmd === 'log_frontend_event')
    .map((c) => c.args.message));
  expect(log).toContain('[capture] two_maps.dem recorded 2 maps: capturing dod_harrington only; dod_anzio is left out (split the demo to capture it)');
});

// #1667: Render While Capturing marks each clip's highlight Captured as the
// clip settles, so the end-of-batch toast must still count it.
test('the end-of-batch toast counts highlights marked per clip as well as at the end', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      calculate_export_pool_space: () => 500e9,
      diagnose_capture_output_paths: () => [],
      steam_state: () => 'ready',
    };
  });
  await page.goto('/tests/e2e/capture-multimap.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.click('#start-capture-btn');
  await page.waitForFunction(() => window.__mockInvocations.some((c) => c.cmd === 'start_capture_batch'));
  const sessionId = await page.evaluate(() => JSON.stringify(window.__mockInvocations.find((c) => c.cmd === 'start_capture_batch').args).match(/"session_id":"([^"]+)"/)[1]);

  // The first clip settles before the batch ends; the second is left to the end check.
  await page.evaluate(async (sid) => {
    const { markClipCaptured } = await import('/src/capture_pane.js');
    markClipCaptured({ session_id: sid, take_key: `${sid}/b0`, source_streak_indices: [0] });
  }, sessionId);
  const blocks = [0, 1].map((i) => ({ take_key: `${sessionId}/b${i}`, take_folder: `D:\cap\b${i}`, source_streak_indices: [i], captured: true, renderable: true }));
  await page.evaluate(([n, p]) => window.__mockEmit(n, p), ['capture_takes_verified', { session_id: sessionId, outcome: 'complete', total_count: 2, captured_count: 2, renderable_count: 2, capture_fps: 240, blocks }]);

  await expect(page.locator('.toast, [class*="toast"]').filter({ hasText: '2 highlight(s) marked Captured' })).toHaveCount(1);
});
