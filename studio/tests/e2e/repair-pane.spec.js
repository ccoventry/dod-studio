// repair_pane.js — the Demo Auditor's Damaged Demos tab (#15): find the demos
// with a gap in the Target Folder, repair one or the ticked ones into
// <name>_repaired.dem, and show what each repair came to.
import { test, expect } from './fixtures.js';

const ONE = 'C:\\demos\\monday-wsod25_r07_m1_h1.dem';
const TWO = 'C:\\demos\\sub\\monday-wsod25_r07_m3_h2.dem';
const found = [
  { path: ONE, size_bytes: 82361144, first_hole: { after_secs: 39.2, byte_offset: 2433784, bytes_unread: 79927172 }, repaired: null },
  { path: TWO, size_bytes: 86458948, first_hole: { after_secs: 636.7, byte_offset: 42043000, bytes_unread: 44415948 }, repaired: 'C:\\demos\\sub\\monday-wsod25_r07_m3_h2_repaired.dem' },
];
const REPAIRED = {
  verdict: 'repaired',
  written: 'x',
  holes: [{ before_secs: 39.2, after_secs: 68.6, lost_secs: 29.4, bytes_skipped: 1899767 }],
  seconds_lost: 29.4,
  percent_kept: 96.7,
  ends_at_last_hole: false,
  reasons: [],
};

test.beforeEach(async ({ page }) => {
  await page.goto('/tests/e2e/repair-pane.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate((found) => {
    window.__mockInvokeHandlers.find_damaged_demos_cmd = () => new Promise((resolve) => { window.__finishFind = (rest = {}) => resolve({ demos: found, empty: [], bad_start: [], unread: [], ...rest }); });
  }, found);
  await page.fill('#audit-target-folder-input', 'C:\\demos');
});

async function find(page) {
  await page.click('#repair-find-btn');
  await page.waitForFunction(() => typeof window.__finishFind === 'function');
  await page.evaluate(() => window.__finishFind());
  await expect(page.locator('#repair-status')).toHaveText('2 damaged demos.');
}

test('Find waits for a folder, shows its progress, then lists each damaged demo', async ({ page }) => {
  await page.fill('#audit-target-folder-input', '');
  await expect(page.locator('#repair-find-btn')).toBeDisabled();
  await page.fill('#audit-target-folder-input', 'C:\\demos');
  await page.click('#repair-find-btn');
  await expect(page.locator('#repair-find-btn')).toBeDisabled();
  await page.evaluate(() => window.__mockEmit('repair_scan_progress', { done: 3, total: 12, demo: 'a.dem' }));
  await expect(page.locator('#repair-status')).toHaveText('Checking demos: 3 of 12 (a.dem)');
  await expect(page.locator('#repair-progress .progress-bar-fill')).toHaveAttribute('style', /width: 25%/);
  await page.evaluate(() => window.__finishFind());
  await expect(page.locator('#repair-status')).toHaveText('2 damaged demos.');
  const rows = page.locator('#repair-body tr');
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0)).toContainText('monday-wsod25_r07_m1_h1.dem');
  await expect(rows.nth(0)).toContainText('0:39 (76.2 MB unread)');
  await expect(rows.nth(1).locator('.split-done-chip')).toHaveText('Repaired before');
  await expect(page.locator('#footer-audit-summary')).toHaveText('Damaged demos: 2 | Repaired: 0');
  await expect.poll(() => page.evaluate(() => window.__mockInvocations.find((c) => c.cmd === 'find_damaged_demos_cmd')?.args))
    .toEqual({ folder: 'C:\\demos', recursive: true });
});

test('a row\'s Repair shows its step as it goes, then what was lost and where it was saved', async ({ page }) => {
  await page.evaluate(() => window.__holdRepair());
  await find(page);
  const row = page.locator('#repair-body tr').nth(0);
  await row.locator('.repair-row-btn').click();
  await expect(row.locator('.repair-row-btn')).toBeDisabled();
  await expect(row.locator('.split-progress-text')).toHaveText('Finding the gaps… 0%');
  await page.evaluate((path) => window.__mockEmit('repair_progress', { path, progress: { step: 'reading', fraction: 0.35 } }), ONE);
  await expect(row.locator('.split-progress-text')).toHaveText('Reading the recording… 35%');
  await page.evaluate((r) => window.__finishRepair(r), REPAIRED);
  await expect(row.locator('.repair-result')).toContainText('Repaired: 1 gap cut out (29 s of recording lost, 96.7% kept). Saved as monday-wsod25_r07_m1_h1_repaired.dem.');
  await expect(row.locator('.repair-result')).toHaveAttribute('title', 'Gaps, in time since the recording started: 0:39–1:08 (29 s)');
  await expect(row.locator('.split-progress')).toHaveCount(0);
  await expect(row.locator('.repair-show-btn')).toHaveText('Show in folder');
  // So Repair Checked, pressed later, writes no second repair of it.
  await expect(row.locator('.repair-tick')).not.toBeChecked();
  await expect(page.locator('#footer-audit-summary')).toHaveText('Damaged demos: 2 | Repaired: 1');
});

test('a demo the queue repairs meanwhile is not repaired a second time, and its row says why (#1735)', async ({ page }) => {
  await find(page);
  await page.evaluate(async (path) => {
    const { DEMO_JOB, beginDemoJob } = await import('/src/queue_demo_jobs.js');
    window.__endQueueJob = beginDemoJob(path, DEMO_JOB.REPAIR);
  }, ONE);
  const row = page.locator('#repair-body tr').nth(0);
  await row.locator('.repair-row-btn').click();
  await expect(row.locator('.repair-result')).toHaveText('Not started: the demo queue is repairing or splitting this demo now. Try again once that ends.');
  expect(await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'repair_demo_cmd').length)).toBe(0);
  await page.evaluate(() => window.__endQueueJob());
});

test("the maps chip's tooltip names each map, and one map recorded twice once", async ({ page }) => {
  await page.evaluate((found) => {
    const maps = [['dod_anzio', 'dod_anzio'], ['dod_anzio', 'dod_flash']];
    const multi = found.map((d, i) => ({ ...d, maps: maps[i] }));
    window.__mockInvokeHandlers.find_damaged_demos_cmd = () => new Promise((resolve) => { window.__finishFind = () => resolve({ demos: multi, empty: [], bad_start: [], unread: [] }); });
  }, found);
  await find(page);
  const chip = (i) => page.locator('#repair-body tr').nth(i).locator('.split-demo-meta');
  await expect(chip(0)).toHaveAttribute('title', 'dod_anzio each time');
  await expect(chip(1)).toHaveAttribute('title', 'dod_anzio, dod_flash');
});

test('while a row\'s Repair runs, its Repair & Split waits, so the demo is repaired once', async ({ page }) => {
  await page.evaluate((found) => {
    const multi = found.map((d) => ({ ...d, maps: ['dod_anzio', 'dod_pandemic_aim'] }));
    window.__mockInvokeHandlers.find_damaged_demos_cmd = () => new Promise((resolve) => { window.__finishFind = () => resolve({ demos: multi, empty: [], bad_start: [], unread: [] }); });
    window.__holdRepair();
  }, found);
  await find(page);
  const row = page.locator('#repair-body tr').nth(0);
  await row.locator('.repair-row-btn').click();
  await expect(row.locator('.repair-split-btn')).toBeDisabled();
  await page.evaluate((r) => window.__finishRepair(r), REPAIRED);
  await expect(row.locator('.repair-result')).toContainText('Repaired: 1 gap cut out');
  await expect(row.locator('.repair-split-btn')).toBeEnabled();
  const calls = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'repair_demo_cmd').length);
  expect(calls).toBe(1);
});

test('a demo repaired and split from its row is unticked', async ({ page }) => {
  await page.evaluate(([demo, repaired]) => {
    const piece = (index) => ({ index, path: `C:\\demos\\x_split${index + 1}.dem`, map: 'dod_a', seconds: 900, size_bytes: 1 });
    window.__mockInvokeHandlers.find_damaged_demos_cmd = () => ({ demos: [{ ...demo, maps: ['dod_a', 'dod_b'] }], empty: [], bad_start: [], unread: [] });
    window.__mockInvokeHandlers.repair_demo_cmd = () => ({ ...repaired, written: 'C:\\demos\\x_repaired.dem' });
    window.__mockInvokeHandlers.split_demo_auto = () => ({ written: [piece(0), piece(1)], already: [], cut_short: [], left_out: [], cancelled: false });
  }, [found[0], REPAIRED]);
  await page.click('#repair-find-btn');
  const row = page.locator('#repair-body tr').nth(0);
  await expect(row.locator('.repair-tick')).toBeChecked();
  await row.locator('.repair-split-btn').click();
  await expect(page.locator('#footer-audit-summary')).toHaveText('Damaged demos: 1 | Repaired: 1');
  await expect(row.locator('.repair-tick')).not.toBeChecked();
});

// During its split step the backend no longer counts the repair as running.
test("a row's Repair & Split is known to the rest of Studio until it ends, and waits for one started in the Demo Analyzer", async ({ page }) => {
  await page.evaluate((found) => {
    const multi = found.map((d) => ({ ...d, maps: ['dod_anzio', 'dod_pandemic_aim'] }));
    window.__mockInvokeHandlers.find_damaged_demos_cmd = () => new Promise((resolve) => { window.__finishFind = () => resolve({ demos: multi, empty: [], bad_start: [], unread: [] }); });
    window.__holdRepair();
  }, found);
  await find(page);
  const row = page.locator('#repair-body tr').nth(0);
  const isKnown = () => page.evaluate(async (path) => (await import('/src/queue_demo_jobs.js')).isRepairedOutside({ path }), ONE);
  await page.evaluate(async (path) => { window.__endOutside = (await import('/src/queue_demo_jobs.js')).beginOutsideRepair(path); }, ONE);
  await row.locator('.repair-split-btn').click();
  await expect(row.locator('.repair-result')).toHaveText('Not started: a repair of this demo is already running.');
  await page.evaluate(() => window.__endOutside());

  await row.locator('.repair-split-btn').click();
  await expect.poll(isKnown).toBe(true);
  await page.waitForFunction(() => typeof window.__finishRepair === 'function');
  await page.evaluate(() => window.__finishRepair({ verdict: 'refused', written: null, holes: [], seconds_lost: 0, percent_kept: 0, ends_at_last_hole: false, reasons: ['x'] }));
  await expect(row.locator('.repair-result')).toContainText('Not saved');
  expect(await isKnown()).toBe(false);
});

test('Repair Checked repairs only the ticked demos, and says when a repair was not saved', async ({ page }) => {
  await page.evaluate(() => {
    window.__mockInvokeHandlers.repair_demo_cmd = () => ({
      verdict: 'refused', written: null, holes: [], seconds_lost: 0, percent_kept: 0, ends_at_last_hole: false,
      reasons: ['3 entity counts disagree with what the game holds'],
    });
  });
  await find(page);
  await page.locator('#repair-body tr').nth(1).locator('.repair-tick').uncheck();
  await page.click('#repair-checked-btn');
  await expect(page.locator('#repair-status')).toHaveText('Repaired 0 of 1 demo.');
  const calls = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'repair_demo_cmd').map((c) => c.args.path));
  expect(calls).toEqual([ONE]);
  await expect(page.locator('#repair-body tr').nth(0).locator('.repair-result'))
    .toHaveText('Not saved: the repaired demo failed a check (3 entity counts disagree with what the game holds).');
});

// What a repair from the tab came to is Highlight Details' and the queue's
// too (repair_status.js, #1974), as it is from every other Repair.
test("a row's Repair remembers what it came to for the rest of Studio, and a repair already running changes nothing", async ({ page }) => {
  await page.evaluate(() => {
    window.__mockInvokeHandlers.repair_demo_cmd = ({ path }) => (path.includes('h1')
      ? { verdict: 'refused', written: null, holes: [], seconds_lost: 0, percent_kept: 0, ends_at_last_hole: false, reasons: ['3 entity counts disagree'] }
      : Promise.reject({ message: `${path}: cannot read the file: access denied`, already_running: false }));
  });
  await find(page);
  const rows = page.locator('#repair-body tr');
  await rows.nth(0).locator('.repair-row-btn').click();
  await expect(rows.nth(0).locator('.repair-result')).toContainText('Not saved');
  await rows.nth(1).locator('.repair-row-btn').click();
  // Shown as its text, as before the error carried a flag.
  await expect(rows.nth(1).locator('.repair-result')).toHaveText(`Repair failed: ${TWO}: cannot read the file: access denied`);
  const tries = await page.evaluate(async ([one, two]) => {
    const { repairableStatus } = await import('/src/repair_status.js');
    return [repairableStatus.lastTry(one), repairableStatus.lastTry(two)];
  }, [ONE, TWO]);
  expect(tries).toEqual([
    { verdict: 'refused', reasons: ['3 entity counts disagree'] },
    { verdict: 'failed', error: 'monday-wsod25_r07_m3_h2.dem: cannot read the file: access denied' },
  ]);
  // Turned away because another repair of it runs: nothing was tried.
  await page.evaluate(() => {
    window.__mockInvokeHandlers.repair_demo_cmd = ({ path }) => Promise.reject({ message: `${path} is already being repaired`, already_running: true });
  });
  await rows.nth(0).locator('.repair-row-btn').click();
  await expect(rows.nth(0).locator('.repair-result')).toHaveText('Not started: a repair of this demo is already running.');
  const after = await page.evaluate(async (one) => (await import('/src/repair_status.js')).repairableStatus.lastTry(one), ONE);
  expect(after).toEqual({ verdict: 'refused', reasons: ['3 entity counts disagree'] });
});

test("a row's Repair that finds nothing to cut out is remembered, so the queue stops offering Repair", async ({ page }) => {
  await page.evaluate(() => {
    window.__mockInvokeHandlers.repair_demo_cmd = () => ({
      verdict: 'not_damaged', written: null, holes: [], seconds_lost: 0, percent_kept: 100, ends_at_last_hole: false, reasons: [],
    });
  });
  await find(page);
  await page.locator('#repair-body tr').nth(0).locator('.repair-row-btn').click();
  await expect(page.locator('#repair-body tr').nth(0).locator('.repair-result')).toContainText('Not damaged');
  const answer = await page.evaluate(async (one) => (await import('/src/repair_status.js')).repairableStatus.last(one), ONE);
  expect(answer).toBe(false);
});

test('Cancel during Repair Checked stops the run, not only the demo it is on', async ({ page }) => {
  await page.evaluate(() => {
    // As repair_demo_cmd ends once cancel_demo_repair is asked for it.
    window.__mockInvokeHandlers.repair_demo_cmd = () => new Promise((resolve) => {
      window.__mockInvokeHandlers.cancel_demo_repair = () => resolve({
        verdict: 'cancelled', written: null, holes: [], seconds_lost: 0, percent_kept: 100, ends_at_last_hole: false, reasons: [],
      });
    });
  });
  await find(page);
  await page.locator('#repair-body tr').nth(1).locator('.repair-tick').check();
  await page.click('#repair-checked-btn');
  await expect(page.locator('#repair-status')).toContainText('Repairing 1 of 2');
  await page.click('#repair-cancel-btn');
  await expect(page.locator('#repair-status')).toHaveText('Cancelled: repaired 0 of 2 demos.');
  const calls = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'repair_demo_cmd').map((c) => c.args.path));
  expect(calls).toEqual([ONE]);
});

test('a demo repaired before starts unticked, so Repair Checked writes no second copy of it', async ({ page }) => {
  await find(page);
  const ticks = page.locator('#repair-body .repair-tick');
  await expect(ticks.nth(0)).toBeChecked();
  await expect(ticks.nth(1)).not.toBeChecked();
});

test('files that hold no demo or could not be read are named, never called fine', async ({ page }) => {
  await page.click('#repair-find-btn');
  await page.waitForFunction(() => typeof window.__finishFind === 'function');
  await page.evaluate(() => window.__finishFind({
    demos: [], empty: ['C:\\demos\\zeros.dem'], bad_start: ['C:\\demos\\start.dem'], unread: [{ path: 'C:\\demos\\held.dem', error: 'in use' }],
  }));
  await expect(page.locator('#repair-status')).toHaveText('No gap or missing end in the files that could be read. '
    + '1 file has no demo in it (empty, only zeros, or cut off at the very start), so there is nothing to repair: zeros.dem. '
    + "1 file doesn't start like a demo, which Repair can't mend: start.dem. Its recording may still be there, so keep it. "
    + "1 file couldn't be read, so it wasn't checked: held.dem (in use).");
});
