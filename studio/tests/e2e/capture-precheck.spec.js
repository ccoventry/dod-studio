// Start Capture Batch's checks before the batch (#953): Start greys out and
// the footer line names each check from the click, and a check that stops
// the batch brings Start back with the reason on the line.
import { test, expect } from './fixtures.js';

async function loadHarness(page) {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      // window.__holdDisk holds the disk check after the first pass;
      // window.__freeBytes is what it then finds free.
      calculate_export_pool_space: () => (window.__holdDisk ? new Promise(() => {}) : window.__freeBytes ?? 500e9),
      diagnose_capture_output_paths: () => [],
    };
  });
  await page.goto('/tests/e2e/capture-precheck.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  // The disk-space guard's first pass lets Start go.
  await expect(page.locator('#start-capture-btn')).toBeEnabled();
}

test('the first line shows at once, before any check has answered', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => { window.__holdDisk = true; });
  await page.click('#start-capture-btn');
  await expect(page.locator('#start-capture-btn')).toBeDisabled();
  await expect(page.locator('#batch-status')).toHaveText('Checking the disk space…');
  await expect(page.locator('#capture-progress-container')).toHaveClass(/indeterminate/);
});

test('Start greys out and the line names each check while they run', async ({ page }) => {
  await loadHarness(page);
  await page.click('#start-capture-btn');
  await expect(page.locator('#start-capture-btn')).toBeDisabled();
  await expect(page.locator('#capture-progress-container')).toBeVisible();
  await expect(page.locator('#capture-progress-container')).toHaveClass(/indeterminate/);
  // Held at the demo check until the test settles it.
  await page.waitForFunction(() => window.__demosCalls === 1);
  await expect(page.locator('#batch-status')).toHaveText('Checking the picked demos are where they were…');
  await page.evaluate(() => window.__demosProgress({ done: 3, total: 12 }));
  await expect(page.locator('#batch-status')).toHaveText('Checking the picked demos are where they were (3 of 12)…');
  // A second click while it checks does nothing.
  await page.locator('#start-capture-btn').click({ force: true });
  expect(await page.evaluate(() => window.__demosCalls)).toBe(1);
  // Typing in a field that refreshes the guard leaves Start greyed out.
  await page.evaluate(() => import('/src/capture_pane.js').then((m) => m.refreshLaunchGuard()));
  await expect(page.locator('#start-capture-btn')).toBeDisabled();
});

test('a demo that is missing stops it: Start comes back and the line says why', async ({ page }) => {
  await loadHarness(page);
  await page.click('#start-capture-btn');
  await page.waitForFunction(() => window.__demosCalls === 1);
  await page.evaluate(() => window.__demosDone(false));
  await expect(page.locator('#batch-status')).toContainText('Capture not started: a demo with picked highlights is missing.');
  await expect(page.locator('#start-capture-btn')).toBeEnabled();
  await expect(page.locator('#capture-progress-container')).not.toHaveClass(/indeterminate/);
  await expect(page.locator('#capture-progress-container')).toBeHidden();
});

test('a project first saved while the checks run is the one the batch names', async ({ page }) => {
  await loadHarness(page);
  await page.click('#start-capture-btn');
  await page.waitForFunction(() => window.__demosCalls === 1);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.steam_state = () => 'ready';
    window.__state = { ...window.__state, projectPath: 'C:\\p\\new.dodstudio' };
    window.__demosDone(true);
  });
  await page.waitForFunction(() => window.__mockInvocations.some((c) => c.cmd === 'start_capture_batch'));
  const { payload } = await page.evaluate(() => window.__mockInvocations.find((c) => c.cmd === 'start_capture_batch').args);
  expect(payload.project_path).toBe('C:\\p\\new.dodstudio');
});

test('a project opened behind the open-game window is not the one the batch names', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => {
    window.__state = { ...window.__state, projectPath: 'C:\\p\\first.dodstudio' };
    window.__mockInvokeHandlers.check_engine_processes = () => true;
  });
  await page.click('#start-capture-btn');
  await page.waitForFunction(() => window.__demosCalls === 1);
  await page.evaluate(() => window.__demosDone(true));
  // The window is up: Start is back, and a project opens from Explorer.
  await expect(page.locator('#start-capture-btn')).toBeEnabled();
  await page.evaluate(() => { window.__state = { ...window.__state, projectPath: 'C:\\p\\other.dodstudio', projectCount: 1, currentScannedDemos: [] }; });
  await page.click('#process-modal-force-relaunch-btn');
  await page.waitForFunction(() => window.__mockInvocations.some((c) => c.cmd === 'start_capture_batch'));
  const { payload } = await page.evaluate(() => window.__mockInvocations.find((c) => c.cmd === 'start_capture_batch').args);
  expect(payload.project_path).toBe('C:\\p\\first.dodstudio');
});

test('a question answered no says it was not started', async ({ page }) => {
  await loadHarness(page);
  await page.click('#start-capture-btn');
  await page.waitForFunction(() => window.__demosCalls === 1);
  // 'handled': the demo check asked something and the answer was no.
  await page.evaluate(() => window.__demosDone('handled'));
  await expect(page.locator('#batch-status')).toHaveText('Not started.');
  await expect(page.locator('#start-capture-btn')).toBeEnabled();
});

test('the question about Google Drive demos cancelled stops it without blaming a missing demo (#1993)', async ({ page }) => {
  await loadHarness(page);
  await page.click('#start-capture-btn');
  await page.waitForFunction(() => window.__demosCalls === 1);
  await page.evaluate(() => window.__demosDone(null));
  await expect(page.locator('#batch-status')).toHaveText('Not started.');
  await expect(page.locator('#start-capture-btn')).toBeEnabled();
  await expect(page.locator('.toast-error')).toHaveCount(0);
});

test('the disk is checked again when a demo was copied to this PC meanwhile (#1993)', async ({ page }) => {
  await loadHarness(page);
  await page.click('#start-capture-btn');
  await page.waitForFunction(() => window.__demosCalls === 1);
  await page.evaluate(() => {
    window.__freeBytes = 0;
    window.__state.currentScannedDemos[0].path = 'D:\\dod\\anzio.dem';
    window.__demosDone(true);
  });
  await expect(page.locator('#batch-status')).toHaveText(/Configure at least one Capture Output directory with free space/);
  const calls = await page.evaluate(() => window.__mockInvocations.map((c) => c.cmd));
  expect(calls).not.toContain('validate_paths');
  expect(calls).not.toContain('start_capture_batch');
});

// #1983: a demo cut off before its end has no directory. It plays up to the
// cut, so Start offers Repair first or Start anyway, and Cancel stops.
async function askAboutCutOff(page) {
  await loadHarness(page);
  await page.evaluate(() => { window.__mockInvokeHandlers.demos_without_directory = ({ paths }) => paths.map((path) => ({ path, missing_end: true })); });
  await page.click('#start-capture-btn');
  await page.waitForFunction(() => window.__demosCalls === 1);
  await page.evaluate(() => window.__demosDone(true));
  await expect(page.locator('#themed-confirm-title')).toHaveText('1 demo was cut off before its end');
  await expect(page.locator('#themed-confirm-message')).toContainText('It plays up to the cut');
  await expect(page.locator('#themed-confirm-message')).toContainText('If you can still copy or download the full demo, add it to the queue again to bring them back.');
  await expect(page.locator('#themed-confirm-details')).toContainText('anzio.dem');
  await expect(page.locator('#themed-confirm-choices button')).toHaveText(['Repair first', 'Start anyway']);
}
const pathsChecked = (page) => page.waitForFunction(() => window.__mockInvocations.some((c) => c.cmd === 'validate_paths'));

test('a demo cut off before its end: Cancel stops the batch', async ({ page }) => {
  await askAboutCutOff(page);
  await page.click('#themed-confirm-cancel-btn');
  await expect(page.locator('#start-capture-btn')).toBeEnabled();
  expect(await page.evaluate(() => window.__mockInvocations.some((c) => c.cmd === 'validate_paths'))).toBe(false);
  expect(await page.evaluate(() => window.__repairs)).toEqual([]);
});

test('a demo cut off before its end: Start anyway goes on without repairing', async ({ page }) => {
  await askAboutCutOff(page);
  await page.locator('#themed-confirm-choices button', { hasText: 'Start anyway' }).click();
  await pathsChecked(page);
  expect(await page.evaluate(() => window.__repairs)).toEqual([]);
});

test('a demo cut off before its end: Repair first repairs it with the line saying so, then starts on the repaired copy', async ({ page }) => {
  await askAboutCutOff(page);
  await page.evaluate(() => {
    window.__holdRepair = true;
    window.__mockInvokeHandlers.steam_state = () => 'ready';
  });
  await page.locator('#themed-confirm-choices button', { hasText: 'Repair first' }).click();
  await expect(page.locator('#batch-status')).toHaveText('Repairing demos first (1 of 1)…');
  await expect(page.locator('#start-capture-btn')).toBeDisabled();
  expect(await page.evaluate(() => window.__mockInvocations.some((c) => c.cmd === 'validate_paths'))).toBe(false);
  await page.evaluate(() => window.__repairDone());
  // The batch reads the queue again, so it plays the repaired copy: the
  // streak's own source_demo, not only its uid, and the checks after the
  // repair (the WAD check) read the copy too.
  await page.waitForFunction(() => window.__mockInvocations.some((c) => c.cmd === 'start_capture_batch'));
  const { payload } = await page.evaluate(() => window.__mockInvocations.find((c) => c.cmd === 'start_capture_batch').args);
  expect(payload.streaks.map((s) => s.source_demo)).toEqual(['C:\\demos\\anzio_repaired.dem']);
  expect(payload.streak_uids.join(' ')).toContain('anzio_repaired.dem');
  const wads = await page.evaluate(() => window.__mockInvocations.find((c) => c.cmd === 'demo_missing_wads').args);
  expect(wads.demoPaths).toEqual(['C:\\demos\\anzio_repaired.dem']);
  expect(await page.evaluate(() => window.__repairs)).toEqual(['C:\\demos\\anzio.dem']);
});

test('a demo cut off before its end: Cancel Batch during Repair first cancels the repair and does not start the batch', async ({ page }) => {
  await askAboutCutOff(page);
  await page.evaluate(() => { window.__holdRepair = true; });
  await page.locator('#themed-confirm-choices button', { hasText: 'Repair first' }).click();
  await expect(page.locator('#batch-status')).toHaveText('Repairing demos first (1 of 1)…');
  await expect(page.locator('#cancel-batch-btn')).toBeEnabled();
  await page.click('#cancel-batch-btn');
  await expect(page.locator('#cancel-batch-btn')).toBeDisabled();
  const cancelled = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'cancel_demo_repair').map((c) => c.args.path));
  expect(cancelled).toEqual(['C:\\demos\\anzio.dem']);
  // The held repair ends (here it had written its copy before the cancel).
  await page.evaluate(() => window.__repairDone());
  await expect(page.locator('#batch-status')).toHaveText('Not started: Repair first was cancelled. The demo it repaired before that is in the queue in place of the original.');
  const calls = await page.evaluate(() => window.__mockInvocations.map((c) => c.cmd));
  expect(calls).not.toContain('start_capture_batch');
  expect(calls).not.toContain('cancel_capture_batch');
});

test('a demo cut off before its end: Repair first whose copy is not in the queue does not start the batch, and says why', async ({ page }) => {
  await askAboutCutOff(page);
  await page.evaluate(() => {
    window.__dropCopy = true;
    window.__mockInvokeHandlers.steam_state = () => 'ready';
  });
  await page.locator('#themed-confirm-choices button', { hasText: 'Repair first' }).click();
  const line = "Not started: anzio.dem's repaired copy is not in the queue. Check the queue and start again.";
  await expect(page.locator('#batch-status')).toHaveText(line);
  // The checks ended (Start itself stays greyed: nothing is picked now).
  await expect(page.locator('#capture-progress-container')).toBeHidden();
  const calls = await page.evaluate(() => window.__mockInvocations.map((c) => c.cmd));
  expect(calls).not.toContain('start_capture_batch');
  expect(calls).not.toContain('validate_paths');
  const logged = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'log_frontend_event').map((c) => c.args.message));
  expect(logged).toContain(`[repair] before a capture batch: ${line}`);
});

test('a demo cut off before its end: Repair first waiting on the row\'s Repair & Split stops the batch with a line saying it was split', async ({ page }) => {
  await askAboutCutOff(page);
  // The row's Repair & Split runs (held) while the ask is up.
  await page.evaluate(() => import('/src/queue_repair_hint.js').then((m) => {
    m.runRepairJob({ path: 'C:\\demos\\anzio.dem' }, () => new Promise((resolve) => { window.__splitDone = resolve; }), null, 'repairSplit');
  }));
  await page.locator('#themed-confirm-choices button', { hasText: 'Repair first' }).click();
  await expect(page.locator('#batch-status')).toHaveText('Repairing demos first (1 of 1)…');
  await page.evaluate(() => window.__splitDone(true));
  const line = 'Not started: anzio.dem was repaired and split while this waited. Check the queue and start again.';
  await expect(page.locator('#batch-status')).toHaveText(line);
  const calls = await page.evaluate(() => window.__mockInvocations.map((c) => c.cmd));
  expect(calls).not.toContain('start_capture_batch');
  expect(calls).not.toContain('validate_paths');
  expect(await page.evaluate(() => window.__repairs)).toEqual([]);
  const logged = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'log_frontend_event').map((c) => c.args.message));
  expect(logged).toContain(`[repair] before a capture batch: ${line}`);
});

// #1097: a batch the backend refuses once it plans the queue shows one plain
// error toast, with no "queued" toast before it.
const emit = (page, payload) => page.evaluate((p) => window.__mockEmit('capture_status', p), payload);

test('a refused batch shows only its error, in plain words, once', async ({ page }) => {
  await loadHarness(page);
  await page.evaluate(() => { window.__mockInvokeHandlers.steam_state = () => 'ready'; });
  await page.click('#start-capture-btn');
  await page.waitForFunction(() => window.__demosCalls === 1);
  await page.evaluate(() => window.__demosDone(true));
  await page.waitForFunction(() => window.__mockInvocations.some((c) => c.cmd === 'start_capture_batch'));
  const refusal = {
    running: false,
    error: true,
    status: 'Not enough free space on any capture drive for this batch: a clip needs 31.0 GB free on one drive, and the most any one has is 22.0 GB.',
  };
  await emit(page, { running: true, stage: 'preparing', index: 0, total: 0, status: 'Making room…' });
  await emit(page, refusal);
  await expect(page.locator('.toast-error')).toHaveCount(1);
  await expect(page.locator('.toast-error')).toHaveText(`Capture error: ${refusal.status}`);
  // Every toast is logged as it shows (#873), so one that came and went counts too.
  const toasts = await page.evaluate(() => window.__mockInvocations
    .filter((c) => c.cmd === 'log_frontend_event')
    .map((c) => JSON.stringify(c.args))
    .filter((a) => a.includes('[toast ')));
  expect(toasts.filter((a) => a.includes('[toast success]'))).toEqual([]);
  expect(toasts.filter((a) => a.includes('[toast error]'))).toHaveLength(1);
});

test('the space a batch needs counts the HUD streams once the config check finds them on', async ({ page }) => {
  await loadHarness(page);
  const needed = (separateHud) => page.evaluate(async (on) => {
    window.__mockInvokeHandlers.scan_game_configs = () => ({ separateHud: on });
    const m = await import('/src/capture_pane.js');
    await m.refreshInitCommandWarnings();
    const guard = await m.refreshLaunchGuard({
      targetDrives: ['D:/captures'],
      currentScannedDemos: [{ streaks: [{ selected: true, kills: [[0, 10, 'x'], [0, 14, 'y']] }] }],
    });
    return guard.requiredBytes;
  }, separateHud);
  const picture = await needed(false);
  expect(picture).toBeGreaterThan(0);
  expect(await needed(true)).toBe(3 * picture);
});

// #2409's review: without the hook DLL the batch is refused before the slow
// steps (the demo check and its Google Drive copy, Repair first, a running
// game's Force Relaunch), with the backend's own text on the line.
test('a missing hook DLL stops it before any other check', async ({ page }) => {
  const text = "DoD Studio's hook DLL, dodstudio_goldsrc_hooks.dll, isn't in C:\\Studio\\goldsrc-hooks, and DoD Studio doesn't capture without it.";
  await loadHarness(page);
  await page.evaluate((refusal) => { window.__mockInvokeHandlers.capture_hook_dll_missing = () => refusal; }, text);
  await page.click('#start-capture-btn');
  await expect(page.locator('#batch-status')).toHaveText(text);
  await expect(page.locator('#start-capture-btn')).toBeEnabled();
  expect(await page.evaluate(() => window.__demosCalls)).toBe(0);
  const calls = await page.evaluate(() => window.__mockInvocations.map((c) => c.cmd));
  expect(calls).toContain('capture_hook_dll_missing');
  for (const later of ['demos_without_directory', 'running_game_for_batch', 'validate_paths', 'start_capture_batch']) {
    expect(calls).not.toContain(later);
  }
});

test('the line under Start blames OBS only when nothing else greys Start out', async ({ page }) => {
  await loadHarness(page);
  const guardWith = (selected) => page.evaluate(async (ticked) => {
    if (!document.querySelector('#config-capture-mode')) {
      document.body.insertAdjacentHTML('beforeend',
        '<select id="config-capture-mode"><option value="obs"></option></select><div id="disk-space-warning-banner"></div>');
    }
    const { setObsConnected } = await import('/src/obs_status.js');
    const { refreshLaunchGuard } = await import('/src/capture_pane.js');
    setObsConnected(false);
    window.__state.currentScannedDemos[0].streaks[0].selected = ticked;
    await refreshLaunchGuard();
  }, selected);
  const line = page.locator('#disk-space-warning-banner');

  await guardWith(false);
  await expect(line).toContainText('No highlights selected');
  await expect(page.locator('#start-capture-btn')).toBeDisabled();

  await guardWith(true);
  await expect(line).toContainText('Not connected to OBS');
  await expect(page.locator('#start-capture-btn')).toBeEnabled();
});
