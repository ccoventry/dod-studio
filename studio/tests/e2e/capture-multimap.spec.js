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

  await expect(page.locator('.toast, [class*="toast"]').filter({ hasText: '2 highlights marked Captured' })).toHaveCount(1);
});

// The batch is sent with the Kill Range each highlight has then: a change after Start
// leaves the clip Captured, and its row says it was changed since.
test('a Kill Range changed while its batch captures is said on the row, which still turns Captured', async ({ page }) => {
  await openWithDemos(page, [WHOLE]);
  await page.evaluate(() => {
    Object.assign(window.__state.currentScannedDemos[0].streaks[0], { kills: [[10, 1, 'K98'], [20, 2, 'K98']], end_index: 1 });
  });
  await page.click('#start-capture-btn');
  await page.waitForFunction(() => window.__mockInvocations.some((c) => c.cmd === 'start_capture_batch'));

  const said = await page.evaluate(async () => {
    const { payload } = window.__mockInvocations.find((c) => c.cmd === 'start_capture_batch').args;
    const streak = window.__state.currentScannedDemos[0].streaks[0];
    streak.end_index = 0;
    const { markClipCaptured } = await import('/src/capture_pane.js');
    markClipCaptured({ session_id: payload.session_id, take_key: `${payload.session_id}/b0`, source_streak_indices: [0] });
    const { stateHtml } = await import('/src/highlight_card.js');
    return { status: streak.status, box: stateHtml(streak) };
  });
  expect(said.status).toBe('Captured');
  expect(said.box).toContain('changed since');
});

// Only its new take is new, and it is in the project file only once that is saved.
test('a Captured highlight captured again tells the project so, as its clip settles and at the end when it came out short', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      calculate_export_pool_space: () => 500e9,
      diagnose_capture_output_paths: () => [],
      steam_state: () => 'ready',
    };
  });
  await page.goto('/tests/e2e/capture-multimap.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate(() => window.__state.currentScannedDemos.forEach((d) => d.streaks.forEach((s) => { s.status = 'Captured'; })));
  await page.click('#start-capture-btn');
  await page.waitForFunction(() => window.__mockInvocations.some((c) => c.cmd === 'start_capture_batch'));
  const sessionId = await page.evaluate(() => JSON.stringify(window.__mockInvocations.find((c) => c.cmd === 'start_capture_batch').args).match(/"session_id":"([^"]+)"/)[1]);

  const settled = await page.evaluate(async (sid) => {
    const { markClipCaptured } = await import('/src/capture_pane.js');
    const before = window.__projectChanges;
    markClipCaptured({ session_id: sid, take_key: `${sid}/b0`, source_streak_indices: [0] });
    return window.__projectChanges - before;
  }, sessionId);
  expect(settled).toBe(1);

  // Both clips short, so they stay ticked and only the takes tell.
  const blocks = [0, 1].map((i) => ({
    take_key: `${sessionId}/b${i}`, take_folder: `D:\\cap\\b${i}`, source_streak_indices: [i], captured: true, renderable: true, clip_verdict: { short: true },
  }));
  const ended = await page.evaluate(([n, p]) => {
    const before = window.__projectChanges;
    window.__mockEmit(n, p);
    return window.__projectChanges - before;
  }, ['capture_takes_verified', { session_id: sessionId, outcome: 'complete', total_count: 2, captured_count: 2, renderable_count: 2, capture_fps: 240, blocks }]);
  expect(ended).toBe(1);
});

test('a Start refused for a game still open is no longer said once that game has closed', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      calculate_export_pool_space: () => 500e9,
      diagnose_capture_output_paths: () => [],
      steam_state: () => 'ready',
      catch_up_unwatched_batches: () => ({ batches: [], waiting_for_game: true }),
    };
  });
  await page.goto('/tests/e2e/capture-multimap.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate(async () => {
    const { createBatchCatchUp } = await import('/src/batch_catch_up.js');
    await createBatchCatchUp({
      getDemos: () => [], getTakeIndex: () => ({}), getSessionPath: () => null, onStatusChange: () => {}, openProject: () => {}, startCapture: () => {},
    }).start();
  });
  await page.click('#start-capture-btn');
  await expect(page.locator('#batch-status')).toContainText('Not started');
  await page.evaluate(() => window.__mockEmit('batch_catch_up', []));
  await expect(page.locator('#batch-status')).toHaveText('Status: Waiting...');
});

// #2228: a demo damaged before its map starts never loads in the game, so
// Start Capture Batch leaves it out of the batch it sends and names it.
const DAMAGE = { frame_index: 3, byte_offset: 900, bytes_unread: 5000, reason: 'bad frame' };
const DAMAGED_NO_MAP = { name: 'cut.dem', path: 'C:\\demos\\cut.dem', signon_maps: [], damage: DAMAGE };
const WHOLE = { name: 'whole.dem', path: 'C:\\demos\\whole.dem', signon_maps: ['dod_anzio'], damage: null };

/** Opens the harness with `demos` as the queue, each with one picked highlight. */
async function openWithDemos(page, demos) {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      calculate_export_pool_space: () => 500e9,
      diagnose_capture_output_paths: () => [],
      steam_state: () => 'ready',
    };
  });
  await page.goto('/tests/e2e/capture-multimap.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate((list) => {
    window.__state.currentScannedDemos = list.map((d) => ({
      ...d,
      streaks: [{ selected: true, start_index: 0, end_index: 0, kills: [], viewdemo_times: [10] }],
    }));
  }, demos);
}

test('a damaged demo with no map is left out of the batch, which captures the whole demo and names it in a warning toast', async ({ page }) => {
  await openWithDemos(page, [DAMAGED_NO_MAP, WHOLE]);
  await page.click('#start-capture-btn');
  await page.waitForFunction(() => window.__mockInvocations.some((c) => c.cmd === 'start_capture_batch'));

  const uids = await page.evaluate(() => window.__mockInvocations.find((c) => c.cmd === 'start_capture_batch').args.payload.streak_uids);
  expect(uids).toHaveLength(1);
  expect(uids[0]).toContain('whole.dem');
  await expect(page.locator('.toast-warning').filter({ hasText: 'Left out of the batch: cut.dem.' })).toHaveCount(1);
});

test('with only a damaged demo with no map picked, the batch does not start and a toast says why', async ({ page }) => {
  await openWithDemos(page, [DAMAGED_NO_MAP]);
  await page.click('#start-capture-btn');

  await expect(page.locator('.toast-error').filter({ hasText: 'Capture not started: every demo with picked highlights is damaged before its map starts' })).toHaveCount(1);
  const calls = await page.evaluate(() => window.__mockInvocations.map((c) => c.cmd));
  expect(calls).not.toContain('start_capture_batch');
});
