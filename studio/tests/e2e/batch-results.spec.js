// batch_results.js — the Last Batch panel (#172).
import { test, expect } from './fixtures.js';

const streak = (player, kills, at) => ({ target_player: player, kill_count: kills, viewdemo_times: [at], kills: [[0, at, 'garand']], start_index: 0, end_index: 0 });
const DISPATCH = { streaks: [streak('krod', 4, 754), streak('krod', 2, 800), streak('milo', 3, 65)] };
const PAYLOAD = {
  total_count: 3, captured_count: 2, renderable_count: 1,
  blocks: [
    { take_key: 'a', demo_name: 'anzio.dem', source_streak_indices: [0, 1], captured: true, renderable: true, bytes: 1.5 * 1024 ** 3, take_folder: 'C:\caps\a' },
    { take_key: 'b', demo_name: 'flash.dem', source_streak_indices: [2], captured: true, renderable: false, bytes: 300 * 1024 ** 2, take_folder: 'C:\caps\b' },
    { take_key: 'c', demo_name: 'kalt.dem', source_streak_indices: [], captured: false, renderable: false, bytes: 0, take_folder: 'C:\caps\c' },
  ],
};

async function loadHarness(page) {
  await page.goto('/tests/e2e/batch-results.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

test('a finished batch lists each take: what it was, whether it landed, its size', async ({ page }) => {
  await loadHarness(page);
  await expect(page.locator('#batch-results')).toBeHidden();
  await page.evaluate(([p, d]) => { window.__ended('completed', ''); window.__verified(p, d); }, [PAYLOAD, DISPATCH]);
  const panel = page.locator('#batch-results');
  await expect(panel).toBeVisible();
  await expect(panel.locator('.batch-results-summary')).toHaveText(
    "Completed. 2 of 3 takes on disk, 1.79 GB; 1 Render Studio can't use yet.");
  const rows = panel.locator('tbody tr');
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(0)).toContainText('Captured');
  await expect(rows.nth(0)).toContainText('anzio.dem · krod · 4 kills · 12:34 (+1 more, captured as one take)');
  await expect(rows.nth(0)).toContainText('1.50 GB');
  await expect(rows.nth(1)).toContainText("Captured, can't render yet");
  await expect(rows.nth(1)).toContainText('300.0 MB');
  await expect(rows.nth(2)).toContainText('Missing');
  await expect(rows.nth(2).getByRole('button')).toHaveCount(0);
  await rows.nth(0).getByRole('button', { name: 'Open folder' }).click();
  const opened = await page.evaluate(() => window.__mockInvocations.find((c) => c.cmd === 'reveal_in_explorer')?.args.path);
  expect(opened).toBe('C:\caps\a');
});

test('a batch on patched copies still says why once it ended, and the next batch clears it', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(([p, d]) => {
    window.__started();
    window.__patched("this game's DemoPlayer.dll is missing or not a build DoD Studio knows");
    window.__ended('completed', '');
    window.__verified(p, d);
  }, [PAYLOAD, DISPATCH]);
  const summary = page.locator('.batch-results-summary');
  await expect(summary).toContainText("couldn't jump to its clips: this game's DemoPlayer.dll is missing or not a build DoD Studio knows.");
  await page.evaluate(() => { window.__started(); window.__ended('completed', ''); });
  await expect(summary).not.toContainText('patched');
});

test('a cancelled batch shows the clips it never reached as not reached, not missing (#1434)', async ({ page }) => {
  await loadHarness(page);
  const [a, b, c] = PAYLOAD.blocks;
  const cancelled = {
    ...PAYLOAD, captured_count: 1, renderable_count: 1, ended_by: 'cancel',
    blocks: [a, { ...b, captured: false, bytes: 0 }, { ...c, not_reached: true }],
  };
  await page.evaluate(([p, d]) => { window.__ended('cancelled', ''); window.__verified(p, d); }, [cancelled, DISPATCH]);
  const rows = page.locator('#batch-results tbody tr');
  await expect(rows.nth(1)).toContainText('Missing');
  await expect(rows.nth(2)).toContainText('Not reached: the batch was cancelled first');
  await expect(rows.nth(2)).toHaveClass(/batch-results-row-not_reached/);
  await expect(rows.nth(2).getByRole('button')).toHaveCount(0);
});

test('the takes can arrive before the outcome, an error says why, and the next batch clears it', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(([p, d]) => window.__verified(p, d), [PAYLOAD, DISPATCH]);
  await expect(page.locator('.batch-results-summary')).toHaveText(/^2 of 3 takes on disk/);
  await page.evaluate(() => window.__ended('error', 'The game crashed on dod_kalt'));
  await expect(page.locator('.batch-results-summary')).toHaveText(/^Stopped: The game crashed on dod_kalt\. 2 of 3/);
  await expect(page.locator('.batch-results-summary')).toHaveClass(/batch-results-error/);
  await page.evaluate(() => window.__started());
  await expect(page.locator('#batch-results')).toBeHidden();
});

test('a batch that ended before the game shows its line and never says it is checking takes (#1899)', async ({ page }) => {
  await loadHarness(page);
  const line = 'Capture cancelled before the game started. Nothing was captured.';
  await page.evaluate((l) => window.__ended('cancelled', l, { noTakeCheck: true }), line);
  const summary = page.locator('.batch-results-summary');
  await expect(summary).toHaveText(`Cancelled. ${line}`);
  await expect(page.locator('#batch-results')).not.toContainText('Checking');
  await page.evaluate(() => window.__ended('error', 'No room on D:', { noTakeCheck: true }));
  await expect(summary).toHaveText('Stopped: No room on D:.');
  // A batch that reached the game still waits for its take check.
  await page.evaluate(() => window.__ended('cancelled', 'Cancelled'));
  await expect(summary).toHaveText('Cancelled. Checking the takes on disk…');
  await page.evaluate(() => window.__started());
  await expect(page.locator('#batch-results')).toBeHidden();
});

test('an engine abort before the game, and a line ending in a full stop, show no checking and no double stop (#1899)', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => window.__ended('error', 'Capture Engine Aborted: HLAE would not start.', { noTakeCheck: true }));
  const summary = page.locator('.batch-results-summary');
  await expect(summary).toHaveText('Stopped: Capture Engine Aborted: HLAE would not start.');
});

test('a pre-game end does not show the previous rows or totals (#1899)', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(([p, d]) => { window.__ended('completed', ''); window.__verified(p, d); }, [PAYLOAD, DISPATCH]);
  await expect(page.locator('#batch-results tbody tr')).toHaveCount(3);
  await page.evaluate(() => window.__ended('error', 'No highlights in the batch', { noTakeCheck: true }));
  await expect(page.locator('#batch-results tbody tr')).toHaveCount(0);
  await expect(page.locator('.batch-results-summary')).toHaveText('Stopped: No highlights in the batch.');
});

test('an OBS batch shows what OBS dropped per take and names the fix (#172)', async ({ page }) => {
  await loadHarness(page);
  const clip = (n, folder, skipped, lagging) => ({
    clip: n, take_folder: folder, recording: false, skipped_pct: skipped, missed_pct: 0,
    skipped: Math.round(skipped * 12), frames: 1200, missed: 0, rendered: 1200, lagging, capture_fps: 120,
  });
  const [a, b] = PAYLOAD.blocks;
  await page.evaluate(([p, d, x, y]) => {
    window.__obsClip(x);
    window.__obsClip(y);
    window.__ended('completed', '');
    window.__verified(p, d);
  }, [PAYLOAD, DISPATCH, clip(1, a.take_folder, 34.2, true), clip(2, b.take_folder, 0.3, false)]);
  const panel = page.locator('#batch-results');
  await expect(panel.locator('.batch-results-summary')).toContainText(
    'OBS dropped frames in 1 of 2 takes. Lower OBS Capture FPS to 60');
  const rows = panel.locator('tbody tr');
  await expect(rows.nth(0)).toContainText('OBS: 34.2% skipped');
  await expect(rows.nth(0).locator('.batch-results-obs-lagging')).toHaveCount(1);
  await expect(rows.nth(1)).toContainText('OBS: 0.3% skipped');
  await expect(rows.nth(1).locator('.batch-results-obs-lagging')).toHaveCount(0);
  await page.evaluate(() => window.__started());
  await page.evaluate(([p, d]) => { window.__ended('completed', ''); window.__verified(p, d); }, [PAYLOAD, DISPATCH]);
  await expect(panel.locator('.batch-results-summary')).not.toContainText('OBS');
});

test('the panel can be hidden until the next batch', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => window.__ended('cancelled', ''));
  await expect(page.locator('.batch-results-summary')).toHaveText('Cancelled. Checking the takes on disk…');
  await page.click('.batch-results-close');
  await expect(page.locator('#batch-results')).toBeHidden();
});

test('a clip Cancel cut short shows as a partial take, not a captured one (#1081)', async ({ page }) => {
  await loadHarness(page);
  const payload = {
    total_count: 2, captured_count: 1, renderable_count: 1,
    blocks: [
      { ...PAYLOAD.blocks[0] },
      { take_key: 'b', demo_name: 'flash.dem', source_streak_indices: [2], captured: false, renderable: false, cut_short: true, bytes: 200 * 1024 ** 2, take_folder: 'C:/caps/b' },
    ],
  };
  await page.evaluate(([p, d]) => { window.__ended('cancelled', ''); window.__verified(p, d); }, [payload, DISPATCH]);
  await expect(page.locator('.batch-results-summary')).toHaveText(/^Cancelled\. 1 of 2 takes on disk/);
  const row = page.locator('#batch-results tbody tr').nth(1);
  await expect(row).toContainText('Cut short by Cancel (partial take, not captured)');
  await expect(row).toContainText('200.0 MB');
  await expect(row.getByRole('button', { name: 'Open folder' })).toHaveCount(1);
});

test('a clip the game closing cut short says the game closed, not Cancel', async ({ page }) => {
  await loadHarness(page);
  const payload = {
    total_count: 2, captured_count: 1, renderable_count: 1,
    blocks: [
      { ...PAYLOAD.blocks[0] },
      { take_key: 'b', demo_name: 'flash.dem', source_streak_indices: [2], captured: false, renderable: false, cut_short: true, cut_by: 'game_closed', bytes: 200 * 1024 ** 2, take_folder: 'C:/caps/b' },
    ],
  };
  await page.evaluate(([p, d]) => { window.__ended('error', 'the game closed'); window.__verified(p, d); }, [payload, DISPATCH]);
  await expect(page.locator('.batch-results-summary')).toHaveText(/^Stopped: the game closed\. 1 of 2 takes on disk/);
  const row = page.locator('#batch-results tbody tr').nth(1);
  await expect(row).toContainText('Cut short: the game closed (partial take, not captured)');
  await expect(row).toHaveClass(/batch-results-row-cut_short/);
  await expect(row.getByRole('button', { name: 'Open folder' })).toHaveCount(1);
});

test('a take that stopped writing early shows as a partial take with its length (#1105)', async ({ page }) => {
  await loadHarness(page);
  const payload = {
    total_count: 2, captured_count: 1, renderable_count: 1,
    blocks: [
      { ...PAYLOAD.blocks[0] },
      { take_key: 'b', demo_name: 'flash.dem', source_streak_indices: [2], captured: false, renderable: false, cut_short: true, short_take: { video_secs: 1.83, audio_secs: 10.04 }, bytes: 300 * 1024 ** 2, take_folder: 'C:/caps/b' },
    ],
  };
  await page.evaluate(([p, d]) => { window.__ended('completed', ''); window.__verified(p, d); }, [payload, DISPATCH]);
  await expect(page.locator('.batch-results-summary')).toContainText('1 of 2 takes on disk');
  const row = page.locator('#batch-results tbody tr').nth(1);
  await expect(row).toContainText('Video stops early: 1.8 s of 10.0 s (partial take, not captured)');
  await expect(row).toHaveClass(/batch-results-row-short/);
  await expect(row.getByRole('button', { name: 'Open folder' })).toHaveCount(1);
});

test('a take rendered and deleted while capturing reads captured and rendered, with no size or folder (#2111)', async ({ page }) => {
  await loadHarness(page);
  const [a] = PAYLOAD.blocks;
  const payload = { ...PAYLOAD, captured_count: 1, renderable_count: 1, blocks: [{ ...a, renderable: false, rendered: true, bytes: 2048 }] };
  await page.evaluate(([p, d]) => { window.__ended('error', 'OBS lost'); window.__verified(p, d); }, [payload, DISPATCH]);
  const row = page.locator('#batch-results tbody tr').first();
  await expect(row).toHaveClass(/batch-results-row-rendered/);
  await expect(row).toContainText('Captured and rendered');
  await expect(row.locator('td').nth(2)).toHaveText('—');
  await expect(row.getByRole('button')).toHaveCount(0);
  await expect(page.locator('.batch-results-summary')).not.toContainText("can't use yet");
});

test('a take Studio deletes after the check stops showing on disk, rendered or not (#2272)', async ({ page }) => {
  await loadHarness(page);
  const blocks = [
    { take_key: 'a', demo_name: 'anzio.dem', source_streak_indices: [0], captured: true, renderable: true, bytes: 1.5 * 1024 ** 3, take_folder: 'C:/caps/a' },
    { take_key: 'b', demo_name: 'flash.dem', source_streak_indices: [2], captured: true, renderable: true, bytes: 300 * 1024 ** 2, take_folder: 'C:/caps/b' },
    { take_key: 'c', demo_name: 'kalt.dem', source_streak_indices: [1], captured: true, renderable: true, bytes: 200 * 1024 ** 2, take_folder: 'C:/caps/c' },
  ];
  await page.evaluate(([p, d]) => { window.__ended('completed', ''); window.__verified(p, d); }, [{ blocks }, DISPATCH]);
  const summary = page.locator('.batch-results-summary');
  await expect(summary).toHaveText('Completed. 3 of 3 takes on disk, 1.99 GB.');
  await page.evaluate(() => window.__mockEmit('takes_deleted', [
    // Take cleanup after its render: named by its take0000 folder, matched by its block.
    { take_folder: 'C:/caps/a/take0000', block_folder: 'c:\\caps\\a', take_key: 'a', rendered: true },
    // Delete Take before any render.
    { take_folder: 'C:/caps/b', block_folder: 'C:/caps/b', take_key: 'b', rendered: false },
  ]));
  const rows = page.locator('#batch-results tbody tr');
  await expect(rows.nth(0)).toContainText('Captured and rendered');
  await expect(rows.nth(0)).toContainText('—');
  await expect(rows.nth(0).getByRole('button')).toHaveCount(0);
  await expect(rows.nth(1)).toContainText('Captured, take deleted since');
  await expect(rows.nth(1)).toHaveClass(/batch-results-row-deleted/);
  await expect(rows.nth(1).getByRole('button')).toHaveCount(0);
  await expect(rows.nth(2)).toContainText('200.0 MB');
  await expect(rows.nth(2).getByRole('button', { name: 'Open folder' })).toHaveCount(1);
  await expect(summary).toHaveText('Completed. 1 of 3 takes on disk, 200.0 MB.');
  await expect.poll(() => page.evaluate(() => window.__mockInvocations
    .filter((c) => c.cmd === 'log_frontend_event').map((c) => c.args.message)
    .some((m) => m === "Last Batch: marked 2 takes Studio deleted after the batch's take check."))).toBe(true);
});

test('a take Studio deleted before the check ended is marked when the rows arrive, until the next batch (#2272)', async ({ page }) => {
  await loadHarness(page);
  // The check finds the take gone, so it reports it not captured.
  const blocks = [{ take_key: 'a', demo_name: 'anzio.dem', source_streak_indices: [0], captured: false, renderable: false, bytes: 0, take_folder: 'C:/caps/a' }];
  await page.evaluate(() => window.__started());
  await page.evaluate(() => window.__mockEmit('takes_deleted', [{ take_folder: 'C:/caps/a', block_folder: 'C:/caps/a', take_key: 'a', rendered: false }]));
  await page.evaluate(([p, d]) => { window.__ended('completed', ''); window.__verified(p, d); }, [{ blocks }, DISPATCH]);
  await expect(page.locator('#batch-results tbody tr').nth(0)).toContainText('Captured, take deleted since');
  await expect(page.locator('.batch-results-summary')).toHaveText('Completed. 0 of 1 take on disk, 0.0 MB.');
  await expect.poll(() => page.evaluate(() => window.__mockInvocations
    .filter((c) => c.cmd === 'log_frontend_event').map((c) => c.args.message)
    .some((m) => m === "Last Batch: marked 1 take Studio deleted after the batch's take check."))).toBe(true);
  // The next batch starts with nothing deleted.
  await page.evaluate(([p, d]) => { window.__started(); window.__ended('completed', ''); window.__verified(p, d); }, [{ blocks }, DISPATCH]);
  await expect(page.locator('#batch-results tbody tr').nth(0)).toContainText('Missing');
  await expect(page.locator('#batch-results tbody tr').nth(0)).not.toContainText('deleted');
});

test('a fully rendered batch take cleanup deleted reads no take on disk, and a deleted partial take says so (#2272)', async ({ page }) => {
  await loadHarness(page);
  const blocks = [
    { take_key: 'a', demo_name: 'anzio.dem', source_streak_indices: [0], captured: true, renderable: true, bytes: 1.5 * 1024 ** 3, take_folder: 'C:/caps/a' },
    { take_key: 'b', demo_name: 'flash.dem', source_streak_indices: [2], captured: true, renderable: true, bytes: 300 * 1024 ** 2, take_folder: 'C:/caps/b' },
    { take_key: 'c', demo_name: 'kalt.dem', source_streak_indices: [1], captured: false, renderable: false, cut_short: true, bytes: 200 * 1024 ** 2, take_folder: 'C:/caps/c' },
  ];
  await page.evaluate(([p, d]) => { window.__ended('completed', ''); window.__verified(p, d); }, [{ blocks }, DISPATCH]);
  await page.evaluate(() => window.__mockEmit('takes_deleted', [
    { take_folder: 'C:/caps/a', take_key: 'a', rendered: true },
    { take_folder: 'C:/caps/b', take_key: 'b', rendered: true },
    { take_folder: 'C:/caps/c', take_key: 'c', rendered: false },
  ]));
  const rows = page.locator('#batch-results tbody tr');
  await expect(rows.nth(0)).toContainText('Captured and rendered');
  await expect(rows.nth(1)).toContainText('Captured and rendered');
  await expect(rows.nth(2)).toContainText('Cut short by Cancel (partial take, not captured); take deleted since');
  await expect(rows.nth(2).getByRole('button')).toHaveCount(0);
  await expect(page.locator('.batch-results-summary')).toHaveText('Completed. 0 of 3 takes on disk, 0.0 MB.');
});
