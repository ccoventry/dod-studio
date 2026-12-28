// Temporary: pictures for the PR, read back from the job's log.
import { test, expect } from './fixtures.js';
import { bootClips, makeDemos, uid } from './new-clips-page-data.js';
import { emit, goTo, startBatch } from './new-clips-batch-data.js';

async function shoot(page, name) {
  for (const [w, h] of [[1440, 900], [800, 600]]) {
    await page.setViewportSize({ width: w, height: h });
    await page.waitForTimeout(400);
    const shot = await page.screenshot({ type: 'jpeg', quality: 60 });
    const text = shot.toString('base64');
    for (let i = 0; i * 3000 < text.length; i += 1) console.log(`SHOT ${name}-${w} ${i} ${text.slice(i * 3000, (i + 1) * 3000)}`);
  }
}

test('pictures', async ({ page }) => {
  test.setTimeout(90_000);
  await bootClips(page, { gameRuns: true });
  await shoot(page, 'waiting-for-game');
  const [, anzio, flash, kalt] = makeDemos();
  const uids = [uid(anzio, anzio.streaks[1]), uid(flash, flash.streaks[0]), uid(kalt, kalt.streaks[0])];
  const block = (n, more) => ({ demo_name: `demo ${n}`, take_key: `session_9/take000${n}`, take_folder: `H:/captures/session_9/take000${n}`, source_streak_indices: [n - 1], bytes: 2e9, ...more });
  await emit(page, 'batch_catch_up', [{
    session_id: 'session_9', project_path: null, streak_uids: uids, capture_mode: 'obs', capture_fps: 120,
    blocks: [block(1, { captured: true, renderable: true }), block(2, { cut_short: true, cut_by: 'game_closed' }), block(3, { captured: true, renderable: true })],
  }]);
  await page.locator('#themed-confirm-cancel-btn').click();
  await expect(page.locator('.clips-strip')).toContainText('2 of 3 captured');
  await shoot(page, 'ran-while-closed');
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.locator('.shell-item[data-page="demos"]').click();
  await page.locator('#batch-results').scrollIntoViewIfNeeded();
  await shoot(page, 'last-batch');
});

test('held pictures', async ({ page }) => {
  await bootClips(page);
  await startBatch(page);
  await goTo(page, 1);
  await emit(page, 'capture_clip_recorded', { clip: 1 });
  await emit(page, 'capture_room_status', { state: 'held', short_bytes: 43e9, eta_seconds: 120 });
  await emit(page, 'capture_batch_held', { held: true });
  await page.waitForTimeout(1200);
  await shoot(page, 'waiting-for-room');
});
