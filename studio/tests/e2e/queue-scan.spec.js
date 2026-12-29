// queue_scan.js's folder listing (#843) and its progress line and bar (#951),
// driven against tests/e2e/queue-scan.html.
import { test, expect } from './fixtures.js';

async function gotoHarness(page) {
  await page.goto('/tests/e2e/queue-scan.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

async function startAddFolder(page, folder) {
  await page.evaluate((f) => { window.__added = window.__addDemoFolder(f); }, folder);
  await page.waitForFunction(() => typeof window.__finishScan === 'function');
}

test('listing a drive shows its progress, and Cancel while listing adds nothing', async ({ page }) => {
  await gotoHarness(page);
  const status = page.locator('#scan-status');
  const cancel = page.locator('#cancel-scan-btn');

  await startAddFolder(page, 'F:/');
  // The moment the scan starts, before the backend has said anything.
  // It says so, with the clock, and the bar slides rather than sitting
  // empty (#951).
  await expect(status).toHaveText(/^Looking for demos… · 0:0\d$/);
  await expect(cancel).toBeEnabled();
  await expect(page.locator('#add-folder-btn')).toBeDisabled();
  await expect(page.locator('#scan-progress')).not.toHaveAttribute('hidden');
  await expect(page.locator('#scan-progress')).toHaveClass(/indeterminate/);
  await expect(page.locator('#scan-progress')).toBeVisible();

  await page.evaluate(() => window.__mockEmit('scan_progress', {
    scanned: 0, found: 0, cancelled: false, listing: true, folders: 120, demos: 3,
    status: 'Looking for demos: 120 folders read, 3 demos found',
  }));
  await expect(status).toHaveText(/^Looking for demos: 120 folders, 3 demos found · 0:0\d$/);
  // No earlier scan of F:/ to measure against: still sliding.
  await expect(page.locator('#scan-progress')).toHaveClass(/indeterminate/);
  await expect(cancel).toBeEnabled();

  await cancel.click();
  const cancels = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'cancel_scan'));
  expect(cancels).toHaveLength(1);
  // The status line says it is stopping, rather than a toast that the
  // cancelled one would follow a moment later.
  await expect(status).toHaveText(/^Cancelling… · 0:0\d$/);
  await expect(cancel).toBeDisabled();
  // A listing line that was already on its way doesn't take that back.
  await page.evaluate(() => window.__mockEmit('scan_progress', {
    scanned: 0, found: 0, cancelled: false, listing: true, folders: 130, demos: 3,
    status: 'Looking for demos: 130 folders read, 3 demos found',
  }));
  await expect(status).toHaveText(/^Cancelling… · 0:0\d$/);

  await page.evaluate(() => window.__mockEmit('scan_progress', {
    scanned: 0, found: 0, status: 'Cancelled', cancelled: true, unchanged: 0, skipped: [],
  }));
  await page.evaluate(() => window.__finishScan({ demos: [], unchanged: 0, copies: [], cancelled: true }));
  await page.evaluate(() => window.__added);
  await expect(status).toHaveText(/^Cancelled after \d+\.\d s: nothing added$/);
  await expect(page.locator('.toast', { hasText: 'Scan cancelled, nothing added' })).toBeVisible();
  await expect(page.locator('.toast', { hasText: 'Scan complete' })).toHaveCount(0);
  await expect(page.locator('.toast', { hasText: 'cancellation requested' })).toHaveCount(0);
  // A drive the user gave up on is not remembered.
  expect(await page.evaluate(() => window.__recent)).toEqual([]);
  await expect(page.locator('#add-folder-btn')).toBeEnabled();
  await expect(cancel).toBeDisabled();
  await expect(page.locator('#scan-progress')).toHaveAttribute('hidden');
});

test('Cancel while checking which demos are new asks the backend once and adds nothing (#1992)', async ({ page }) => {
  await gotoHarness(page);
  const status = page.locator('#scan-status');
  const cancel = page.locator('#cancel-scan-btn');

  await startAddFolder(page, 'E:/demos');
  await page.evaluate(() => window.__mockEmit('scan_progress', {
    scanned: 0, found: 0, cancelled: false, keying: true, keyed: 40, total: 381,
    status: 'Checking which demos are new: 40 of 381',
  }));
  await expect(status).toHaveText(/^Checking which demos are new/);
  await expect(cancel).toBeEnabled();

  await cancel.click();
  const cancels = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'cancel_scan'));
  expect(cancels).toHaveLength(1);
  await expect(status).toHaveText(/^Cancelling… · 0:0\d$/);
  await expect(cancel).toBeDisabled();
  // A keying line already on its way doesn't take that back.
  await page.evaluate(() => window.__mockEmit('scan_progress', {
    scanned: 0, found: 0, cancelled: false, keying: true, keyed: 41, total: 381,
    status: 'Checking which demos are new: 41 of 381',
  }));
  await expect(status).toHaveText(/^Cancelling… · 0:0\d$/);

  await page.evaluate(() => window.__mockEmit('scan_progress', {
    scanned: 0, found: 0, status: 'Cancelled', cancelled: true, unchanged: 0, skipped: [],
  }));
  await page.evaluate(() => window.__finishScan({ demos: [], unchanged: 0, copies: [], cancelled: true }));
  await page.evaluate(() => window.__added);
  await expect(status).toHaveText(/^Cancelled after \d+\.\d s: nothing added$/);
  expect(await page.evaluate(() => window.__recent)).toEqual([]);
  await expect(page.locator('#add-folder-btn')).toBeEnabled();
  await expect(cancel).toBeDisabled();
});

test('a folder whose scan finishes goes into Recent (#533)', async ({ page }) => {
  await gotoHarness(page);
  await startAddFolder(page, 'D:/demos');
  await page.evaluate(() => window.__finishScan({ demos: [], unchanged: 0, copies: [], cancelled: false }));
  await page.evaluate(() => window.__added);
  await expect(page.locator('.toast', { hasText: 'Scan complete (0 demos found)' })).toBeVisible();
  expect(await page.evaluate(() => window.__recent)).toEqual(['D:/demos']);
});

test('Include subfolders goes with the scan and is saved when changed (#531)', async ({ page }) => {
  await gotoHarness(page);
  await startAddFolder(page, 'D:/demos');
  await page.evaluate(() => window.__finishScan({ demos: [], unchanged: 0, copies: [], cancelled: false }));
  await page.evaluate(() => window.__added);
  let scans = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'scan_directory'));
  expect(scans[0].args.includeSubfolders).toBe(true);

  await page.locator('#scan-include-subfolders').uncheck();
  expect(await page.evaluate(() => window.__saves)).toBe(1);
  await page.evaluate(() => { window.__finishScan = null; });
  await startAddFolder(page, 'D:/demos');
  await page.evaluate(() => window.__finishScan({ demos: [], unchanged: 0, copies: [], cancelled: false }));
  await page.evaluate(() => window.__added);
  scans = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'scan_directory'));
  expect(scans[1].args.includeSubfolders).toBe(false);
});

test('a scan stopped by the depth cap says so in a toast (#531)', async ({ page }) => {
  await gotoHarness(page);
  await startAddFolder(page, 'D:/');
  await page.evaluate(() => window.__finishScan({
    demos: [], unchanged: 0, copies: [], cancelled: false,
    cap: { depth: true, entries: false, max_depth: 6, max_entries: 50000 },
  }));
  await page.evaluate(() => window.__added);
  await expect(page.locator('.toast', { hasText: 'folders more than 6 levels down were not read' })).toBeVisible();
});

test('dropped demos and folders scan together, and the folders go into Recent (#530)', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => { window.__added = window.__addDropped(['D:/a.dem'], ['D:/one', 'D:/two']); });
  await page.waitForFunction(() => typeof window.__finishScan === 'function');
  const scans = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'scan_directory'));
  expect(scans[0].args.paths).toEqual(['D:/a.dem', 'D:/one', 'D:/two']);
  await page.evaluate(() => window.__finishScan({ demos: [], unchanged: 0, copies: [], cancelled: false }));
  await page.evaluate(() => window.__added);
  // The first folder dropped ends up on top.
  expect(await page.evaluate(() => window.__recent)).toEqual(['D:/one', 'D:/two']);
});

test('one bar from looking for demos, through reading them, to grouping them', async ({ page }) => {
  await gotoHarness(page);
  const status = page.locator('#scan-status');
  const bar = page.locator('#scan-progress');
  const width = () => page.evaluate(() => parseFloat(document.querySelector('#scan-progress .progress-bar-fill').style.width));

  // A first scan of D:/demos lists 40 folders, which the next one measures against.
  await startAddFolder(page, 'D:/demos');
  await page.evaluate(() => window.__mockEmit('scan_progress', {
    scanned: 0, found: 0, cancelled: false, listing: true, folders: 40, demos: 2,
  }));
  await page.evaluate(() => window.__finishScan({ demos: [], unchanged: 2, copies: [], cancelled: false }));
  await page.evaluate(() => window.__added);
  await expect(status).toHaveText(/^Done in \d+\.\d s: 2 already in the queue$/);
  await expect(bar).toHaveAttribute('hidden');

  await page.evaluate(() => { delete window.__finishScan; });
  await startAddFolder(page, 'D:/demos');
  await page.evaluate(() => window.__mockEmit('scan_progress', {
    scanned: 0, found: 0, cancelled: false, listing: true, folders: 20, demos: 1,
  }));
  await expect(status).toHaveText(/^Looking for demos: 20 folders \(about 40 last time\), 1 demo found · /);
  await expect(bar).not.toHaveClass(/indeterminate/);
  // Half of the last scan's folders, on the looking step's twentieth of the bar.
  expect(await width()).toBe(2.5);

  // Then each listed demo's first 64 KB, to skip the queued ones and copies.
  await page.evaluate(() => window.__mockEmit('scan_progress', {
    scanned: 0, found: 0, cancelled: false, keying: true, keyed: 1, total: 2,
    status: 'Checking which demos are new: 1 of 2',
  }));
  await expect(status).toHaveText(/^Checking which demos are new: 1 of 2 · /);
  expect(await width()).toBe(7.5);

  await page.evaluate(() => window.__mockEmit('scan_progress', {
    scanned: 1, found: 1, cancelled: false, total: 2, cached: 0, parsed: 1,
    status: 'Reading demos: 1 of 2, b.dem',
  }));
  await expect(status).toHaveText(/^Reading demos: 1 of 2, b\.dem · /);
  expect(await width()).toBe(50);

  await page.evaluate(() => window.__mockEmit('scan_progress', {
    scanned: 2, found: 2, status: 'Complete', cancelled: false, unchanged: 0, skipped: [],
  }));
  await page.evaluate(() => window.__finishScan({
    demos: [{ path: 'D:/demos/a.dem', name: 'a.dem', streaks: [] }, { path: 'D:/demos/b.dem', name: 'b.dem', streaks: [] }],
    unchanged: 0, copies: [], cancelled: false,
  }));
  // The new demos are grouped by match on the same bar, still running.
  await page.waitForFunction(() => typeof window.__finishGrouping === 'function');
  await expect(status).toHaveText(/^Grouping by match… · /);
  expect(await width()).toBe(90);
  await expect(page.locator('#add-folder-btn')).toBeDisabled();
  await page.evaluate(() => window.__mockEmit('match_group_progress', { done: 1, total: 2 }));
  await expect(status).toHaveText(/^Grouping by match: 1 of 2 · /);
  expect(await width()).toBe(95);

  await page.evaluate(() => window.__finishGrouping());
  await page.evaluate(() => window.__added);
  await expect(status).toHaveText(/^Done in \d+\.\d s: 2 demos added$/);
  await expect(bar).toHaveAttribute('hidden');
  await expect(page.locator('#add-folder-btn')).toBeEnabled();
  await expect(page.locator('.toast', { hasText: 'Scanning' })).toHaveCount(0);
});

test('an earlier scan\'s last event leaves the next scan\'s line and Cancel alone (#1737)', async ({ page }) => {
  await gotoHarness(page);
  const status = page.locator('#scan-status');
  const cancel = page.locator('#cancel-scan-btn');

  await startAddFolder(page, 'D:/one');
  const firstId = await page.evaluate(() => window.__scanId);
  await page.evaluate(() => window.__finishScan({ demos: [], unchanged: 0, copies: [], cancelled: false, skipped: 0 }));
  await page.evaluate(() => window.__added);

  await page.evaluate(() => { delete window.__finishScan; });
  await startAddFolder(page, 'D:/two');
  const secondId = await page.evaluate(() => window.__scanId);
  expect(secondId).not.toBe(firstId);
  await expect(cancel).toBeEnabled();

  // The first scan's final event lands now, with a demo it could not read.
  await page.evaluate((id) => window.__mockEmit('scan_progress', {
    scan_id: id, scanned: 1, found: 0, status: 'Complete', cancelled: false, unchanged: 0,
    skipped: [{ name: 'x.dem', reason: 'not a demo' }],
  }), firstId);
  await expect(cancel).toBeEnabled();

  await page.evaluate(() => window.__finishScan({ demos: [], unchanged: 0, copies: [], cancelled: false, skipped: 0 }));
  await page.evaluate(() => window.__added);
  await expect(status).toHaveText(/^Done in \d+\.\d s/);
  await expect(status).not.toContainText('could not be read');
});

// Demos DoD Studio's own tests made (#2135) are left out by the backend; the
// line the scan ends on says how many.
test('a scan that left test demos out says how many', async ({ page }) => {
  await gotoHarness(page);
  await startAddFolder(page, 'E:/demos');
  await page.evaluate(() => window.__finishScan({ demos: [], unchanged: 0, copies: [], cancelled: false, test_demos: 3 }));
  await page.evaluate(() => window.__added);
  await expect(page.locator('#scan-status')).toHaveText(/^Done in \d+\.\d s: no demos found, 3 test demos left out$/);
});
