// The capture batch's footer bar (#952), driven against
// tests/e2e/capture-precheck.html (initCaptureUI with the Capture footer):
// one bar for the whole batch that never goes backwards across its steps,
// a sliding block over a step it can't measure, plain step lines, and
// "Done in" at the end.
import { test, expect } from './fixtures.js';

async function loadHarness(page) {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      calculate_export_pool_space: () => 500e9,
      diagnose_capture_output_paths: () => [],
    };
  });
  await page.goto('/tests/e2e/capture-precheck.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

const emit = (page, payload) => page.evaluate((p) => window.__mockEmit('capture_status', p), payload);
const fillPct = (page) => page.evaluate(() => parseFloat(document.querySelector('#capture-progress-bar').style.width) || 0);
const slide = (page) => page.locator('#capture-progress-container .progress-bar-step');

const STEPS = [
  { stage: 'preparing', index: 0, total: 0, measured: false, status: 'Getting demos ready…' },
  { stage: 'reading_again', index: 0, total: 1, status: 'Reading anzio.dem again for its clip times (1 of 1)' },
  { stage: 'preparing', index: 0.4, total: 2, measured: true, status: 'Getting demos ready: 1 of 2 (anzio.dem, 40%)' },
  { stage: 'preparing', index: 2, total: 2, measured: true, status: 'Getting demos ready: 2 of 2' },
  { stage: 'starting', index: 0, total: 3, status: 'Starting the game for anzio.dem (demo 1 of 2)' },
  { stage: 'loading', index: 0, total: 3, status: 'Loading anzio.dem…' },
  { stage: 'capturing', index: 0, total: 3, status: 'Capturing clip 1 of 3 (anzio.dem)' },
  { stage: 'capturing', index: 1, total: 3, status: 'Capturing clip 2 of 3 (anzio.dem)', seconds_left: 30 },
  { stage: 'loading', index: 2, total: 3, status: 'Loading avalanche.dem…' },
  { stage: 'capturing', index: 2, total: 3, status: 'Capturing clip 3 of 3 (avalanche.dem)', seconds_left: 10 },
  { stage: 'checking', index: 0, total: 3, status: 'Checking the takes: 0 of 3' },
  { stage: 'checking', index: 3, total: 3, status: 'Checking the takes: 3 of 3' },
];

test('one bar for the whole batch: it never goes backwards across the steps', async ({ page }) => {
  await loadHarness(page);
  let shown = 0;
  for (const step of STEPS) {
    await emit(page, { running: true, ...step });
    await expect(page.locator('#batch-status')).toContainText(step.status);
    const pct = await fillPct(page);
    expect(pct, step.status).toBeGreaterThanOrEqual(shown);
    shown = pct;
  }
  expect(shown).toBe(100);
  await emit(page, { running: false, status: 'Complete', clips_captured: 3, clips_total: 3 });
  await expect(page.locator('#batch-status')).toHaveText(/^Done in \d+(\.\d)? s: 3 clips captured$/);
  expect(await fillPct(page)).toBe(100);
  await expect(slide(page)).toHaveCount(0);
});

// Whatever the patching notification's own setting, the page says why a batch
// runs on patched copies.
test('a batch that can\'t jump to its clips says why as it starts patching', async ({ page }) => {
  await loadHarness(page);
  const patching = (why) => page.evaluate((w) => window.__mockEmit('capture_patching_started', { total: 2, why: w }), why);
  await patching("this game's DemoPlayer.dll is missing or not a build DoD Studio knows");
  await expect(page.locator('.toast-warning')).toHaveCount(1);
  await expect(page.locator('.toast-warning')).toContainText("can't jump to its clips: this game's DemoPlayer.dll is missing or not a build DoD Studio knows.");
});

test('a step it can\'t measure keeps the fill and slides a block over it', async ({ page }) => {
  await loadHarness(page);
  await emit(page, { running: true, stage: 'capturing', index: 1, total: 4, status: 'Capturing clip 2 of 4 (anzio.dem)' });
  await expect(slide(page)).toHaveCount(1);
  const fill = await fillPct(page);
  expect(fill).toBeCloseTo(32, 5);
  // The block covers the clip being recorded, from the fill on.
  const left = await slide(page).evaluate((el) => parseFloat(el.style.left));
  expect(left).toBeCloseTo(fill, 5);
  // The clock runs on the line.
  await expect(page.locator('#batch-status')).toHaveText(/Capturing clip 2 of 4 \(anzio\.dem\) · 0:0\d/);
  // Nothing measured inside the check of the takes' count: no block.
  await emit(page, { running: true, stage: 'checking', index: 2, total: 4, status: 'Checking the takes: 2 of 4' });
  await expect(slide(page)).toHaveCount(0);
});

test('Cancel is greyed out while the takes are checked, after a Cancel too', async ({ page }) => {
  await loadHarness(page);
  const cancel = page.locator('#cancel-batch-btn');
  await emit(page, { running: true, stage: 'capturing', index: 1, total: 4, status: 'Capturing clip 2 of 4' });
  await expect(cancel).toBeEnabled();
  await emit(page, { running: true, stage: 'checking', index: 0, total: 4, status: 'Checking the takes: 0 of 4' });
  await expect(cancel).toBeDisabled();

  // The cancel resolves before the game closes; the check that follows is
  // the same batch, so Cancel stays greyed out and the line keeps its clock.
  await emit(page, { running: true, stage: 'capturing', index: 2, total: 4, status: 'Capturing clip 3 of 4' });
  await cancel.click();
  await expect(cancel).toBeDisabled();
  await emit(page, { running: true, stage: 'checking', index: 2, total: 4, status: 'Checking the takes: 2 of 4' });
  await expect(cancel).toBeDisabled();
  await expect(page.locator('#batch-status')).toHaveText(/Checking the takes: 2 of 4 · 0:0\d/);
});

test('a cancelled batch says so and empties the bar', async ({ page }) => {
  await loadHarness(page);
  await emit(page, { running: true, stage: 'capturing', index: 1, total: 4, status: 'Capturing clip 2 of 4' });
  await emit(page, { running: false, status: 'Cancelled', cancelled: true, clips_captured: 1, clips_total: 4 });
  await expect(page.locator('#batch-status')).toHaveText('Cancelled');
  expect(await fillPct(page)).toBe(0);
  await expect(slide(page)).toHaveCount(0);
});

// #1888: a cancel before the game started ends on its line, not "Done".
test('a batch cancelled before the game says so', async ({ page }) => {
  await loadHarness(page);
  await emit(page, { running: true, status: 'Making room: 1 of 3', index: 0, total: 3 });
  const line = 'Capture cancelled before the game started. Nothing was captured.';
  await emit(page, { running: false, cancelled: true, status: line });
  await expect(page.locator('#batch-status')).toHaveText(line);
  expect(await fillPct(page)).toBe(0);
});

// #1899: the key reaches Last Batch through capture_pane's own wiring, so a
// batch that never reached the game doesn't wait for a take check.
test('Last Batch shows a pre-game end through the real wiring and never says it is checking', async ({ page }) => {
  await loadHarness(page);
  await emit(page, { running: true, stage: 'preparing', status: 'Making room: 1 of 3', index: 0, total: 3 });
  const line = 'Capture cancelled before the game started. Nothing was captured.';
  await emit(page, { running: false, cancelled: true, no_take_check: true, status: line });
  const panel = page.locator('#batch-results');
  await expect(panel).toContainText(line);
  await expect(panel).not.toContainText('Checking');
  // A batch that reached the game waits for its take check.
  await emit(page, { running: true, stage: 'capturing', index: 0, total: 1, status: 'Capturing clip 1 of 1' });
  await emit(page, { running: false, cancelled: true, status: 'Cancelled' });
  await expect(panel).toContainText('Checking the takes on disk');
});

// #1704: a batch stopped for lack of room mostly ends while the player is
// away from the PC, so it raises a Windows notification with the toast's text,
// under the Errors switch. A Cancel raises none.
const ROOM_WHY = 'Clip 13 needs 1.0 GB more on G:';
const BATCH_RUNNING = { running: true, stage: 'capturing', index: 0, total: 31, status: 'Capturing clip 1 of 31' };
const ROOM_STOP = {
  running: false, status: 'Stopped for room', stopped_for: 'room', stopped_clip: 13, stopped_why: 'clip 13 needs 1.0 GB more on G:',
};

/** Loads the harness with a stand-in for Windows notifications; the function
 *  it returns reads the ones raised so far. */
async function loadWithNotifications(page) {
  await page.addInitScript(() => {
    window.__notifications = [];
    window.Notification = class {
      static permission = 'granted';
      constructor(title, options) { window.__notifications.push({ title, body: options?.body }); }
    };
  });
  await loadHarness(page);
  await page.evaluate(async () => (await import('/src/os_notifications.js')).initOsNotifications());
  return () => page.evaluate(() => window.__notifications);
}

test('a batch stopped for lack of room raises one desktop notification, a Cancel none', async ({ page }) => {
  const raised = await loadWithNotifications(page);
  await emit(page, BATCH_RUNNING);
  await emit(page, { running: false, cancelled: true, status: 'Cancelled' });
  await expect(page.locator('#batch-status')).toHaveText('Cancelled');
  expect(await raised()).toEqual([]);

  await emit(page, BATCH_RUNNING);
  await emit(page, ROOM_STOP);
  await expect(page.locator('.toast').last()).toContainText(ROOM_WHY);
  expect(await raised()).toEqual([{ title: 'Captures stopped early', body: expect.stringMatching(/^Clip 13 needs 1\.0 GB more on G:/) }]);
});

test('with the Errors switch off, a batch stopped for lack of room raises no desktop notification', async ({ page }) => {
  const raised = await loadWithNotifications(page);
  await page.evaluate(async () => (await import('/src/os_notifications.js')).updateNotificationSettings({ notify_error: false }));
  await emit(page, BATCH_RUNNING);
  await emit(page, ROOM_STOP);
  await expect(page.locator('.toast').last()).toContainText(ROOM_WHY);
  expect(await raised()).toEqual([]);
});
