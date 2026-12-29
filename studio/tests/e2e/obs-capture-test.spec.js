// The OBS capture test (#646), driven against tests/e2e/obs-capture-test.html.
// A test clip is a normal batch: the mocked start_capture_batch plays its
// capture_status lines and the obs_test_takes_verified the backend sends for
// a test's session, and obs_test_analyze answers from window.__verdicts.
import { test, expect } from './fixtures.js';

async function gotoHarness(page, { verdicts = {}, gameOpen = false, holdAnalyze = false } = {}) {
  await page.addInitScript(([v, open, hold]) => {
    window.__verdicts = v;
    window.__mockInvokeHandlers = {
      obs_test_connection: () => ({ connected: true, obs_version: '33.0.0', websocket_version: '5', current_profile: '[DoD-Studio]', current_scene: '[DoD-Studio]', canvas: '2560x1440', output: '2560x1440', fps: 120, record_directory: 'D:\\captures', missing_requests: [], warnings: [] }),
      check_engine_processes: () => open,
      steam_state: () => 'ready',
      obs_test_clip: () => ({ demo: 'C:\\Studio\\obs-test\\dodstudio_benchmark_anzio.dem', streak: { start_index: 1, end_index: 2, kills: [] }, pre_roll: 5.5, post_roll: 5.5 }),
      start_capture_batch: ({ payload }) => {
        window.__lastRate = payload.obs_capture_fps;
        const take = `D:\\captures\\${payload.session_id}\\dodstudio_benchmark_anzio_b0`;
        setTimeout(() => window.__mockEmit('capture_status', { running: true, stage: 'starting', status: 'Starting the game…' }), 10);
        setTimeout(() => window.__mockEmit('capture_status', { running: false, status: 'Batch complete' }), 30);
        setTimeout(() => window.__mockEmit('obs_test_takes_verified', { session_id: payload.session_id, blocks: [{ take_folder: take, captured: true }] }), 40);
      },
      obs_test_analyze: () => {
        const verdict = window.__verdicts[window.__lastRate] || { level: 'steady', cause: 'none', skipped_share: 0, missed_share: 0, repeated_share: 0.002, counters_read: true, sound: 'ok' };
        const game = { frames: 5000, avg_fps: 287.6, low1_fps: 240.4, low01_fps: 190.1, max_ms: 6.1, slower_than_obs: 0 };
        const result = { recording: {}, file: { audio_peak_db: -3.2 }, verdict, game };
        if (!hold) return result;
        return new Promise((resolve) => { window.__finishAnalyze = () => resolve(result); });
      },
    };
  }, [verdicts, gameOpen, holdAnalyze]);
  await page.goto('/tests/e2e/obs-capture-test.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

const invocations = (page, cmd) => page.evaluate(
  (c) => window.__mockInvocations.filter((i) => i.cmd === c).map((i) => i.args),
  cmd,
);

const notSteady = { level: 'not_steady', cause: 'encoder', skipped_share: 0.62, missed_share: 0, repeated_share: 0, counters_read: true, sound: 'ok' };

test('one test clip runs as an OBS batch at the current settings, shows its steps, and is deleted', async ({ page }) => {
  await gotoHarness(page, { holdAnalyze: true });
  await page.click('#obs-capture-test-btn');

  // Reading the file is measured: the bar follows the frames read.
  await expect.poll(() => page.evaluate(() => typeof window.__finishAnalyze)).toBe('function');
  await page.evaluate(() => window.__mockEmit('obs_test_progress', { done: 1200, total: 2400 }));
  await expect(page.locator('#obs-test-step')).toHaveText('Reading the clip: frame 1,200 of 2,400');
  await expect(page.locator('#obs-test-bar-fill')).toHaveAttribute('style', /width:\s*50%/);
  await expect(page.locator('#obs-capture-test-btn')).toBeDisabled();
  await expect(page.locator('#obs-test-stop-btn')).toHaveJSProperty('hidden', false);
  await page.evaluate(() => window.__finishAnalyze());

  await expect(page.locator('#obs-test-result')).toContainText('144 fps at OBS Quality High: Sustainable.');
  await expect(page.locator('#obs-test-result')).toContainText('loudest moment -3.2 dB');
  await expect(page.locator('#obs-test-result')).toContainText('The game itself: 288 fps average, 1% low 240 fps');
  await expect(page.locator('#obs-test-rows tr td').nth(5)).toHaveText('288 (240)');
  await expect(page.locator('#obs-test-result')).toContainText('Nothing to change');
  await expect(page.locator('#obs-test-rows tr')).toHaveCount(1);
  await expect(page.locator('#obs-capture-test-btn')).toBeEnabled();

  const [batch] = await invocations(page, 'start_capture_batch');
  expect(batch.payload).toMatchObject({
    capture_mode: 'obs',
    obs_capture_fps: 144,
    obs_recording_quality: 'high',
    pre_roll_seconds: 5.5,
    post_roll_seconds: 5.5,
    capture_directories: ['D:\\captures'],
  });
  expect(batch.payload.streaks).toHaveLength(1);
  // The hook times the game's frames over exactly the clip.
  expect(batch.payload.custom_commands).toEqual([
    { command: 'ds_debug_record_frame_times 1', relation: 'Before', offset_seconds: 5.5 },
    { command: 'ds_debug_record_frame_times 0', relation: 'After', offset_seconds: 5.5 },
  ]);
  expect((await invocations(page, 'obs_test_analyze'))[0].obsFps).toBe(144);
  expect(batch.payload.session_id).toMatch(/^obs_test_\d{8}_\d{6}_144fps$/);
  expect(await invocations(page, 'obs_test_clip')).toEqual([{ seconds: 20, demo: null }]);
  expect(await invocations(page, 'obs_test_watch_start')).toEqual([{ host: '127.0.0.1', port: 4455, password: 'pw' }]);
  const [deleted] = await invocations(page, 'obs_test_delete_take');
  expect(deleted.takeFolder).toBe(`D:\\captures\\${batch.payload.session_id}\\dodstudio_benchmark_anzio_b0`);
});

test('the ladder climbs until a rate clearly fails and recommends one step below the highest steady one', async ({ page }) => {
  await gotoHarness(page, { verdicts: { 165: notSteady } });
  await page.click('#obs-fps-ladder-btn');
  await expect(page.locator('#obs-test-result')).toContainText(
    'Steady up to 144 fps at OBS Quality High on this demo. Recommended: 120 fps (one step lower, for busier maps).',
    { timeout: 10000 },
  );
  await expect(page.locator('#obs-test-result')).toContainText('Why lower: the bundled demo is lighter to encode');
  await expect(page.locator('#obs-test-result')).toContainText("165 fps: Not sustainable, OBS's encoder couldn't keep up.");
  const rates = (await invocations(page, 'start_capture_batch')).map((a) => a.payload.obs_capture_fps);
  expect(rates).toEqual([60, 120, 144, 165]);
  await expect(page.locator('#obs-test-rows tr')).toHaveCount(4);
  // OBS goes back to the user's rate afterwards.
  await expect.poll(async () => (await invocations(page, 'obs_test_connection')).length).toBeGreaterThan(1);
  const last = (await invocations(page, 'obs_test_connection')).pop();
  expect(last.obsCaptureFps).toBe(144);
  // The button offers the recommended rate, not the highest steady one.
  await expect(page.locator('#obs-test-apply-btn')).toHaveText('Use 120 fps');
});

test('"Use N fps" sets OBS Capture FPS to the recommended rate', async ({ page }) => {
  await gotoHarness(page, { verdicts: { 200: notSteady } });
  // The bundled demo's clip is a minute already: no "1-minute clips" box.
  await expect(page.locator('#obs-test-long-label')).toBeHidden();
  await page.click('#obs-fps-ladder-btn');
  await expect(page.locator('#obs-test-apply-btn')).toHaveText('Use 165 fps', { timeout: 10000 });
  // The table still shows every rate tried, the highest steady one included.
  await expect(page.locator('#obs-test-rows tr')).toHaveCount(6);
  await expect(page.locator('#obs-test-rows tr').nth(4).locator('td').first()).toHaveText('180');
  expect((await invocations(page, 'obs_test_clip'))[0]).toEqual({ seconds: 20, demo: null });
  await page.click('#obs-test-apply-btn');
  await expect(page.locator('#config-obs-capture-fps')).toHaveValue('165');
  await expect(page.locator('#obs-test-result')).toContainText('OBS Capture FPS is now 165.');
  expect(await page.evaluate(() => window.__persisted)).toBe(1);
});

test("on the player's own demo the ladder recommends the highest steady rate itself", async ({ page }) => {
  await gotoHarness(page, { verdicts: { 180: notSteady } });
  await page.evaluate(() => { window.__mockInvokeHandlers['plugin:dialog|open'] = () => 'D:/demos/match.dem'; });
  await page.click('#obs-test-demo-pick-btn');
  // A demo of the player's own offers "1-minute clips", and it lengthens the clip.
  await page.check('#obs-test-long');
  await page.click('#obs-fps-ladder-btn');
  await expect(page.locator('#obs-test-result')).toContainText(
    'Steady up to 165 fps at OBS Quality High on your demo (its busiest stretch). Recommended: 165 fps.',
    { timeout: 10000 },
  );
  await expect(page.locator('#obs-test-result')).not.toContainText('Why lower');
  await expect(page.locator('#obs-test-apply-btn')).toHaveText('Use 165 fps');
  expect((await invocations(page, 'obs_test_clip'))[0]).toEqual({ seconds: 60, demo: 'D:/demos/match.dem' });
  // Back on the bundled demo the box hides and unticks.
  await page.click('#obs-test-demo-reset-btn');
  await expect(page.locator('#obs-test-long-label')).toBeHidden();
  await expect(page.locator('#obs-test-long')).not.toBeChecked();
});

test('Stop during the checks starts no game', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.obs_test_watch_start = () => new Promise((resolve) => { window.__watching = resolve; });
  });
  await page.click('#obs-capture-test-btn');
  await page.waitForFunction(() => typeof window.__watching === 'function');
  await page.click('#obs-test-stop-btn');
  await page.evaluate(() => window.__watching());
  await expect(page.locator('#obs-capture-test-btn')).toBeEnabled();
  expect(await invocations(page, 'start_capture_batch')).toEqual([]);
});

test('Stop while OBS is being checked does not start OBS', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.obs_test_connection = () => new Promise((resolve, reject) => { window.__refuseObs = () => reject('connection refused'); });
    // With OBS's own path known, the test would start it when it isn't reachable.
    document.body.insertAdjacentHTML('beforeend', '<input id="config-obs-exe-path" value="C:\\\\obs\\\\obs64.exe" />');
  });
  await page.click('#obs-capture-test-btn');
  await page.waitForFunction(() => typeof window.__refuseObs === 'function');
  await page.click('#obs-test-stop-btn');
  await page.evaluate(() => window.__refuseObs());
  await expect(page.locator('#obs-capture-test-btn')).toBeEnabled();
  await expect(page.locator('#obs-test-result')).toHaveText('Test stopped.');
  const commands = await page.evaluate(() => window.__mockInvocations.map((c) => c.cmd));
  for (const command of ['launch_obs', 'start_capture_batch']) expect(commands).not.toContain(command);
});

test('Stop while Studio looks for an open game does not go on to Steam', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.check_engine_processes = () => new Promise((resolve) => { window.__noGame = () => resolve(false); });
  });
  await page.click('#obs-capture-test-btn');
  await page.waitForFunction(() => typeof window.__noGame === 'function');
  await page.click('#obs-test-stop-btn');
  await page.evaluate(() => window.__noGame());
  await expect(page.locator('#obs-test-result')).toHaveText('Test stopped.');
  expect(await invocations(page, 'steam_state')).toEqual([]);
});

test('Stop while the clip records still deletes the clip', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.start_capture_batch = ({ payload }) => { window.__session = payload.session_id; };
  });
  await page.click('#obs-capture-test-btn');
  await page.waitForFunction(() => !!window.__session);
  await page.click('#obs-test-stop-btn');
  await page.evaluate(() => {
    window.__mockEmit('capture_status', { running: false, status: 'Cancelled' });
    window.__mockEmit('obs_test_takes_verified', { session_id: window.__session, blocks: [{ take_folder: 'D:\\captures\\t\\anzio_b0', captured: true }] });
  });
  await expect(page.locator('#obs-capture-test-btn')).toBeEnabled();
  expect(await invocations(page, 'obs_test_delete_take')).toHaveLength(1);
});

test('an open game stops the test before any batch', async ({ page }) => {
  await gotoHarness(page, { gameOpen: true });
  await page.click('#obs-capture-test-btn');
  await expect(page.locator('#obs-test-result')).toHaveText('Close the game first: the test starts its own.');
  expect(await invocations(page, 'start_capture_batch')).toEqual([]);
  await expect(page.locator('#obs-capture-test-btn')).toBeEnabled();
});

test('"Use another demo…" tests on the picked demo until the bundled one is put back', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => { window.__mockInvokeHandlers['plugin:dialog|open'] = () => 'D:/demos/match.dem'; });
  await page.click('#obs-test-demo-pick-btn');
  await expect(page.locator('#obs-test-demo-name')).toHaveText('match.dem');
  await page.click('#obs-capture-test-btn');
  await expect(page.locator('#obs-test-result')).toContainText('Sustainable');
  expect((await invocations(page, 'obs_test_clip'))[0]).toEqual({ seconds: 20, demo: 'D:/demos/match.dem' });
  await page.click('#obs-test-demo-reset-btn');
  await expect(page.locator('#obs-test-demo-name')).toHaveText('the one that comes with DoD Studio');
  await expect(page.locator('#obs-test-demo-reset-btn')).toHaveJSProperty('hidden', true);
});
