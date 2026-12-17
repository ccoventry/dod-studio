// Watch in Game and Test Capture (#2113), driven against
// tests/e2e/watch-in-game.html: each Highlight Details row gets two Try
// buttons. The mocked watch_in_game plays the backend's watch_progress steps,
// and the mocked start_capture_batch plays a Test Capture's batch and the
// test_capture_takes_verified the backend sends for its session.
import { test, expect } from './fixtures.js';

async function gotoHarness(page, { gameOpen = false, reusePid = 4242, watchFails = null } = {}) {
  await page.addInitScript(([open, pid, fails]) => {
    window.__mockInvokeHandlers = {
      check_engine_processes: () => open,
      steam_state: () => 'ready',
      running_game_for_batch: () => pid,
      reveal_in_explorer: () => null,
      watch_in_game: () => {
        if (fails) return Promise.reject(fails);
        // The backend answers once the game has the batch; the steps come as events.
        window.__watchSteps = (steps) => steps.forEach((s, i) => setTimeout(() => window.__mockEmit('watch_progress', s), 10 * (i + 1)));
        return { pid: 4242, launched: !open };
      },
      start_capture_batch: ({ payload }) => {
        const take = `D:\\captures\\${payload.session_id}\\test_b0`;
        setTimeout(() => window.__mockEmit('capture_status', { running: true, status: 'Recording clip 1 of 1', index: 0, total: 1 }), 10);
        setTimeout(() => window.__mockEmit('capture_status', { running: false, status: 'Batch complete' }), 30);
        setTimeout(() => window.__mockEmit('test_capture_takes_verified', { session_id: payload.session_id, blocks: [{ take_folder: take, captured: true }] }), 40);
      },
    };
  }, [gameOpen, reusePid, watchFails]);
  await page.goto('/tests/e2e/watch-in-game.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

const invocations = (page, cmd) => page.evaluate(
  (c) => window.__mockInvocations.filter((i) => i.cmd === c).map((i) => i.args),
  cmd,
);
const watchButtons = (page) => page.locator('#detail-streaks-table .streak-watch-btn');
const testButtons = (page) => page.locator('#detail-streaks-table .streak-test-capture-btn');

test('each highlight row has Watch in Game and Test Capture buttons under Try', async ({ page }) => {
  await gotoHarness(page);
  await expect(page.locator('#detail-streaks-table th.col-try')).toHaveText('Try');
  await expect(watchButtons(page)).toHaveCount(2);
  await expect(testButtons(page)).toHaveCount(2);
  await expect(watchButtons(page).first()).toHaveAttribute('title', /Watch in Game.*the demo keeps playing/s);
  await expect(testButtons(page).first()).toHaveAttribute('title', /Test Capture: captures 1 s/);
  // The Notes column still takes the room it had.
  const notes = await page.locator('#detail-streaks-table th.col-notes').evaluate((el) => el.getBoundingClientRect().width);
  expect(notes).toBeGreaterThan(200);
});

test('Watch in Game sends the clicked highlight as a capture would plan it and follows it to the pre-roll', async ({ page }) => {
  await gotoHarness(page);
  await watchButtons(page).nth(1).click();
  await expect(page.locator('#watch-progress')).toBeVisible();
  await expect.poll(() => invocations(page, 'watch_in_game').then((c) => c.length)).toBe(1);
  const [{ payload }] = await invocations(page, 'watch_in_game');
  expect(payload.streaks).toHaveLength(1);
  expect(payload.streaks[0].kills[0].time.real_offset.secs).toBe(300);
  expect(payload.hlae_path).toBe('C:\\HLAE\\hlae.exe');
  // Both buttons on every row wait while it starts.
  await expect(watchButtons(page).first()).toBeDisabled();
  await expect(testButtons(page).first()).toBeDisabled();

  await page.evaluate(() => window.__watchSteps([{ stage: 'sending' }, { stage: 'loading' }, { stage: 'seeking' }]));
  await expect(page.locator('#watch-progress-text')).toHaveText('Watch in Game: seeking to the clip…');
  await expect(page.locator('#watch-progress-bar')).toBeVisible();
  await page.evaluate(() => window.__watchSteps([{ stage: 'at_pre_roll', seconds: 9.25 }]));
  await expect(page.locator('#watch-progress-text')).toHaveText('Watch in Game: the clip plays in the game (9.3 s). The demo keeps playing after it.');
  await expect(watchButtons(page).first()).toBeEnabled();
  // Nothing was captured.
  expect(await invocations(page, 'start_capture_batch')).toEqual([]);
});

test('a watch the backend refuses says why and lets the buttons go', async ({ page }) => {
  await gotoHarness(page, { watchFails: 'A capture batch is running.' });
  await watchButtons(page).first().click();
  await expect(page.locator('#watch-progress-text')).toHaveText('Watch in Game did not start: A capture batch is running.');
  await expect(watchButtons(page).first()).toBeEnabled();
});

test('Test Capture records 1 s at the first kill in a test session, in the open game, and opens its folder', async ({ page }) => {
  await gotoHarness(page, { gameOpen: true });
  await testButtons(page).first().click();
  await expect(page.locator('#watch-progress-text')).toHaveText(/^Test Capture landed: D:\\captures\\test_capture_\d{8}_\d{6}\\test_b0$/);
  const [{ payload }] = await invocations(page, 'start_capture_batch');
  expect(payload.session_id).toMatch(/^test_capture_\d{8}_\d{6}$/);
  expect(payload.reuse_game_pid).toBe(4242);
  expect(payload.streaks[0].start_index).toBe(1);
  expect(payload.streaks[0].end_index).toBe(1);
  expect(payload.record_start_lead + payload.record_stop_trail).toBe(1);
  expect(payload.streak_uids).toEqual([]);
  const [{ path }] = await invocations(page, 'reveal_in_explorer');
  expect(path).toMatch(/test_capture_\d{8}_\d{6}\\test_b0$/);
  await expect(testButtons(page).first()).toBeEnabled();
  // The highlight keeps its own kill range.
  expect(await page.evaluate(() => window.__demo.streaks[0].end_index)).toBe(2);
});

test('Test Capture with a game Studio cannot use says to close it, and starts nothing', async ({ page }) => {
  await gotoHarness(page, { gameOpen: true, reusePid: null });
  await testButtons(page).first().click();
  await expect(page.locator('#watch-progress-text')).toHaveText('Test Capture needs a game Studio can use: close the open game, then try again.');
  expect(await invocations(page, 'start_capture_batch')).toEqual([]);
});
