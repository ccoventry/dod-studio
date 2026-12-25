// Watch in Game and Test Capture (#2113), driven against
// tests/e2e/watch-in-game.html: each Highlight Details row gets two Try
// buttons. The mocked watch_in_game plays the backend's watch_progress steps,
// and the mocked start_capture_batch plays a Test Capture's batch and the
// test_capture_takes_verified the backend sends for its session.
import { test, expect } from './fixtures.js';
import { bootWithDemos } from './sizing-data.js';

async function gotoHarness(page, { gameOpen = false, reusePid = 4242, watchFails = null, cancelTest = false } = {}) {
  await page.addInitScript(([open, pid, fails, cancel]) => {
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
        if (cancel) {
          setTimeout(() => window.__mockEmit('capture_status', { running: true, status: 'Starting the game…' }), 10);
          setTimeout(() => window.__mockEmit('capture_status', { running: false, cancelled: true, status: 'Cancelled' }), 30);
          return;
        }
        const take = `D:\\captures\\${payload.session_id}\\test_b0`;
        setTimeout(() => window.__mockEmit('capture_status', { running: true, status: 'Recording clip 1 of 1', index: 0, total: 1 }), 10);
        setTimeout(() => window.__mockEmit('capture_status', { running: false, status: 'Batch complete' }), 30);
        setTimeout(() => window.__mockEmit('test_capture_takes_verified', { session_id: payload.session_id, blocks: [{ take_folder: take, captured: true }] }), 40);
      },
    };
  }, [gameOpen, reusePid, watchFails, cancelTest]);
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
  await expect(watchButtons(page).first()).toHaveAttribute('title', /Watch in Game.*the demo pauses: the play button on the demo bar, or dem_pause 0 in the console, plays on/s);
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
  await expect(page.locator('#watch-progress-text')).toHaveText('Watch in Game: the clip plays in the game (9.3 s). The demo pauses at the clip\'s end.');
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

test('a cancelled Test Capture says so, not that it failed', async ({ page }) => {
  await gotoHarness(page, { cancelTest: true });
  await testButtons(page).first().click();
  await expect(page.locator('#watch-progress-text')).toHaveText('Test Capture cancelled.');
  await expect(page.locator('.toast-error')).toHaveCount(0);
  await expect(testButtons(page).first()).toBeEnabled();
});

test('the Try hints follow the Capture tab when hovered, without a redraw', async ({ page }) => {
  await gotoHarness(page);
  await expect(testButtons(page).first()).not.toHaveAttribute('title', /OBS mode/);
  await page.selectOption('#config-capture-mode', 'obs');
  await testButtons(page).first().hover();
  await expect(testButtons(page).first()).toHaveAttribute('title', /OBS mode starts a fresh game/);
  await watchButtons(page).first().hover();
  await expect(watchButtons(page).first()).toHaveAttribute('title', /OBS mode needs no fresh game/);
});

test('Cancel at the map check starts nothing and says why', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.demo_missing_wads = () => [{ demoPath: 'C:\\demos\\test.dem', demoName: 'test.dem', mapName: 'dod_anjou_a5', wads: ['anjou2.wad'] }];
  });
  await watchButtons(page).first().click();
  await expect(page.locator('#themed-confirm-title')).toHaveText('A map is missing a WAD file');
  await page.click('#themed-confirm-cancel-btn');
  await expect(page.locator('#watch-progress-text')).toHaveText('Not started: you chose not to go ahead at the map check.');
  expect(await invocations(page, 'watch_in_game')).toEqual([]);
  await expect(watchButtons(page).first()).toBeEnabled();
});

test('Test Capture asks the map check too, and Cancel starts no batch', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.demo_missing_wads = () => [{ demoPath: 'C:/demos/test.dem', demoName: 'test.dem', mapName: 'dod_anjou_a5', wads: ['anjou2.wad'] }];
  });
  await testButtons(page).first().click();
  await expect(page.locator('#themed-confirm-title')).toHaveText('A map is missing a WAD file');
  await page.click('#themed-confirm-cancel-btn');
  await expect(page.locator('#watch-progress-text')).toHaveText('Not started: you chose not to go ahead at the map check.');
  expect(await invocations(page, 'start_capture_batch')).toEqual([]);
  await expect(testButtons(page).first()).toBeEnabled();
});

test('with a game open on another build of the map, Watch asks first and Cancel sends nothing', async ({ page }) => {
  await gotoHarness(page, { gameOpen: true });
  await page.evaluate(() => {
    window.__mockInvokeHandlers.open_game_map_warnings = () => ['test.dem: the open game has another build of dod_anzio'];
  });
  await watchButtons(page).first().click();
  await expect(page.locator('#themed-confirm-title')).toHaveText("Some demos won't play on their map version in the open game");
  await page.click('#themed-confirm-cancel-btn');
  await expect(page.locator('#watch-progress-text')).toHaveText('Not started: you chose not to go ahead at the map check.');
  expect(await invocations(page, 'watch_in_game')).toEqual([]);
});

test('a highlight with no kills is refused by both buttons', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => { window.__demo.streaks[0].kills = []; window.__render(); });
  await watchButtons(page).first().click();
  await expect(page.locator('.toast').last()).toContainText('This highlight has no kills to capture.');
  expect(await invocations(page, 'watch_in_game')).toEqual([]);
});

// In the real shell: a Test Capture leaves Last Batch and the row's status as
// they were, and Start Capture Batch waits while a watch is starting.
test.describe('in the app shell', () => {
  test.use({ viewport: { width: 1920, height: 1080 } });

  async function bootShell(page) {
    await bootWithDemos(page, 3);
    await page.evaluate(() => Object.assign(window.__mockInvokeHandlers, {
      check_engine_processes: () => false,
      steam_state: () => 'ready',
      reveal_in_explorer: () => null,
      // Never answers: the watch stays starting.
      watch_in_game: () => new Promise(() => {}),
      start_capture_batch: ({ payload }) => {
        const take = `D:\\captures\\${payload.session_id}\\test_b0`;
        setTimeout(() => window.__mockEmit('capture_status', { running: true, status: 'Capturing clip 1 of 1', index: 0, total: 1 }), 10);
        setTimeout(() => window.__mockEmit('capture_status', { running: false, status: 'Done' }), 30);
        setTimeout(() => window.__mockEmit('test_capture_takes_verified', { session_id: payload.session_id, blocks: [{ take_folder: take, captured: true }] }), 40);
      },
    }));
    await page.locator('#master-demo-table-body tr').nth(1).click();
    await expect(testButtons(page).first()).toBeVisible();
  }

  test('a Test Capture leaves Last Batch and the highlight status alone', async ({ page }) => {
    await bootShell(page);
    const status = page.locator('#detail-streaks-table .streak-status-select').first();
    const before = await status.inputValue();
    await testButtons(page).first().click();
    await expect(page.locator('#watch-progress-text')).toHaveText(/^Test Capture landed: /);
    await expect(page.locator('#batch-results')).toBeHidden();
    await expect(status).toHaveValue(before);
  });

  test('Start Capture Batch waits while a Watch in Game is starting', async ({ page }) => {
    await bootShell(page);
    await page.locator('#detail-streaks-table .streak-select-cb').first().check();
    await expect(page.locator('#start-capture-btn')).toBeEnabled();
    await watchButtons(page).first().click();
    await expect(watchButtons(page).first()).toBeDisabled();
    await page.evaluate(() => document.querySelector('#start-capture-btn').click());
    await expect(page.locator('.toast').last()).toContainText('a Watch in Game or Test Capture is still starting');
    expect(await invocations(page, 'start_capture_batch')).toEqual([]);
  });

  test("Watch in Game is refused while Start Capture Batch's checks run", async ({ page }) => {
    await bootShell(page);
    await page.locator('#detail-streaks-table .streak-select-cb').first().check();
    await expect(page.locator('#start-capture-btn')).toBeEnabled();
    // From here the disk check never answers: Start stays in its checks.
    await page.evaluate(() => Object.assign(window.__mockInvokeHandlers, {
      calculate_export_pool_space: () => new Promise(() => {}),
      capture_pool_room: () => new Promise(() => {}),
    }));
    await page.evaluate(() => document.querySelector('#start-capture-btn').click());
    await expect(page.locator('#start-capture-btn')).toBeDisabled();
    await watchButtons(page).first().click();
    await expect(page.locator('.toast').last()).toContainText('wait for the capture batch to end');
    expect(await invocations(page, 'watch_in_game')).toEqual([]);
  });
});

// #1993: a demo on Google Drive is asked about first; the answer can point the
// highlight at a copy on this PC.
const COPY = 'C:\\Games\\Half-Life\\dod\\test.dem';
const useCopy = (page) => page.evaluate((path) => {
  window.__offer = async (demo) => {
    demo.streaks.forEach((s) => { s.source_demo = path; });
    return true;
  };
}, COPY);

test('Watch in Game and Test Capture play the copy a Google Drive demo got', async ({ page }) => {
  await gotoHarness(page, { gameOpen: true });
  await useCopy(page);
  await testButtons(page).first().click();
  await expect(page.locator('#watch-progress-text')).toHaveText(/^Test Capture landed/);
  const [{ payload: batch }] = await invocations(page, 'start_capture_batch');
  expect(batch.streaks[0].source_demo).toBe(COPY);
  await expect(watchButtons(page).first()).toBeEnabled();
  await watchButtons(page).first().click();
  await expect.poll(() => invocations(page, 'watch_in_game').then((c) => c.length)).toBe(1);
  const [{ payload: watched }] = await invocations(page, 'watch_in_game');
  expect(watched.streaks[0].source_demo).toBe(COPY);
  expect(await page.evaluate(() => window.__offered)).toEqual(['C:\\demos\\test.dem', COPY]);
});

test('cancelled at the Google Drive question, both start nothing and the buttons come back', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => { window.__offer = async () => false; });
  for (const buttons of [watchButtons(page), testButtons(page)]) {
    await buttons.first().click();
    await expect(page.locator('#watch-progress')).toBeHidden();
    await expect(buttons.first()).toBeEnabled();
  }
  expect(await page.evaluate(() => window.__offered)).toHaveLength(2);
  expect(await invocations(page, 'watch_in_game')).toEqual([]);
  expect(await invocations(page, 'start_capture_batch')).toEqual([]);
});

test('a double-click asks once and warns of nothing', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => { window.__offer = () => new Promise((resolve) => { window.__answer = resolve; }); });
  await watchButtons(page).first().dblclick();
  await expect(watchButtons(page).first()).toBeDisabled();
  await expect(testButtons(page).nth(1)).toBeDisabled();
  await expect(page.locator('#watch-progress-text')).toHaveText('Checking where the demo is…');
  expect(await page.evaluate(() => window.__offered)).toHaveLength(1);
  await expect(page.locator('.toast')).toHaveCount(0);
  await page.evaluate(() => window.__answer(true));
  await expect.poll(() => invocations(page, 'watch_in_game').then((c) => c.length)).toBe(1);
});
