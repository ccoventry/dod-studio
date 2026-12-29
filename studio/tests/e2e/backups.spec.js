// backup_pane.js, backup_folders.js and folder_list.js — Demo Auditor › Backups
// (#1331), in the real page: the two folder lists and what they save, what
// Check Backups lists, what Back Up sends and how its rows change, Cancel, and
// a backup folder that isn't connected.
import { test, expect, waitForBoot } from './fixtures.js';

const MB = 1024 * 1024;
const DEMOS = 'D:\\Demos';
const USB = 'E:\\Demos backup';
const CLOUD = 'G:\\My Drive\\DoD demos';
const demo = (name, copies = [], more = {}) => ({
  path: `${DEMOS}\\league\\${name}`, size_bytes: 80 * MB, copies, in_cloud: false, unreadable: false, ...more,
});
const FOUND = [
  demo('avalanche.dem', [{ path: `${USB}\\Demos\\league\\avalanche.dem`, size_only: false }]),
  demo('flash.dem'),
  demo('kalt.dem', [{ path: `${CLOUD}\\old name.dem`, size_only: true }]),
  demo('anzio.dem'),
];
const connected = (path, gb = 200) => ({ path, exists: true, free_bytes: gb * 1024 * MB });

/** Opens the tab with saved folders and a backend that answers at once, but
 *  for the check and the copy, which the test ends. */
async function openTab(page, { folders = [DEMOS], backups = [USB, CLOUD], states = [connected(USB), connected(CLOUD, 41)], picked = null } = {}) {
  await page.addInitScript(({ folders, backups, states, picked }) => {
    const held = (name) => () => new Promise((resolve, reject) => {
      window[`__finish${name}`] = resolve;
      window[`__fail${name}`] = reject;
    });
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [], backup_demo_folders: folders, backup_folders: backups }),
      'plugin:dialog|open': () => picked,
      demo_backup_folders: ({ folders: asked }) => asked.map((path) => states.find((s) => s.path === path) ?? { path, exists: false, free_bytes: null }),
      scan_demo_backups: held('Check'),
      copy_demo_backups: held('Copy'),
    };
  }, { folders, backups, states, picked });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.locator('.nav-tab-btn[data-nav="demo-auditor"]').click();
  await page.locator('[data-auditor-tab="backups"]').click();
}

const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c).map((i) => i.args), cmd);
const finish = (page, name, answer) => page.evaluate(([n, a]) => window[`__finish${n}`](a), [name, answer]);
const found = (demos, more = {}) => ({ demos, missing_folders: [], missing_backups: [], cancelled: false, ...more });
const status = (page) => page.locator('#backup-status');
const rows = (page) => page.locator('#backup-body tr');

async function check(page, answer = found(FOUND)) {
  await page.click('#backup-check-btn');
  await page.waitForFunction(() => !!window.__finishCheck);
  await finish(page, 'Check', answer);
  await expect(page.locator('#backup-check-btn')).toBeEnabled();
}

test('the saved folders show with their free space, and an added one is saved', async ({ page }) => {
  await openTab(page, { backups: [USB, 'F:\\usb'], picked: ['D:\\More'] });
  await expect(page.locator('#audit-target-row')).toBeHidden();
  await expect(page.locator('#backup-folder-list li')).toHaveText([/E:\\Demos backup\s*200\.00 GB free/, /F:\\usb\s*Not connected/]);
  await page.click('#backup-add-demo-folder-btn');
  await expect(page.locator('#backup-demo-folder-list .audit-folder-path')).toHaveText([DEMOS, 'D:\\More']);
  await expect.poll(async () => (await calls(page, 'save_settings')).at(-1)?.settings?.backup_demo_folders).toEqual([DEMOS, 'D:\\More']);
});

test('nothing can be checked without both folders, or copied without a check', async ({ page }) => {
  await openTab(page, { backups: [] });
  await expect(page.locator('#backup-check-btn')).toBeDisabled();
  await expect(page.locator('#backup-copy-btn')).toBeDisabled();
  await expect(page.locator('#backup-folder-list')).toContainText('No backup folder yet');
});

test('a check shows its progress, then every demo, the ones with no backup first', async ({ page }) => {
  await openTab(page);
  await page.click('#backup-check-btn');
  await expect(page.locator('#backup-check-btn')).toBeDisabled();
  await page.evaluate(() => window.__mockEmit('demo_backup_scan_progress', { folders: 3, total: 8, done: 2, current: '\\\\?\\D:\\Demos\\a.dem' }));
  await expect(status(page)).toContainText('Comparing demos: 2 / 8');
  await expect(page.locator('#backup-current')).toHaveText('D:\\Demos\\a.dem');
  await finish(page, 'Check', found(FOUND));
  await expect(rows(page).locator('.backup-demo-name')).toHaveText(['flash.dem', 'anzio.dem', 'kalt.dem', 'avalanche.dem']);
  await expect(rows(page).locator('.backup-state')).toHaveText(['Not backed up', 'Not backed up', 'Size match', 'Backed up']);
  await expect(rows(page).nth(2)).toContainText('G:\\My Drive\\DoD demos\\old name.dem');
  await expect(status(page)).toHaveText('4 demos: 2 backed up (1 by size only), 2 not backed up. 160.0 MB to copy, 200.00 GB free.');
  await expect(page.locator('#footer-audit-summary')).toHaveText('Demos checked: 4 | Backed up: 2 | Not backed up: 2');
  await expect(page.locator('#backup-progress')).toBeHidden();
  expect(await calls(page, 'scan_demo_backups')).toEqual([{ folders: [DEMOS], backups: [USB, CLOUD] }]);
  expect(await calls(page, 'copy_demo_backups')).toEqual([]);
});

test('Back Up copies the missing demos to the picked folder and their rows follow', async ({ page }) => {
  await openTab(page);
  await check(page);
  await page.selectOption('#backup-target', CLOUD);
  await expect(status(page)).toContainText('41.00 GB free');
  await page.click('#backup-copy-btn');
  await expect(page.locator('#backup-folder-list button').first()).toBeDisabled();
  await page.evaluate((mb) => window.__mockEmit('demo_backup_copy_progress', { step: 'checking', file: 'flash.dem', demo: 1, demos: 2, done_bytes: 60 * mb, total_bytes: 160 * mb }), MB);
  await expect(status(page)).toContainText('Checking the copy of 1 of 2: 60.0 MB of 160.0 MB');
  await expect(page.locator('#backup-current')).toHaveText('flash.dem');
  const [flash, anzio] = [FOUND[1].path, FOUND[3].path];
  await finish(page, 'Copy', {
    copied: [{ from: flash, to: `${CLOUD}\\Demos\\league\\flash.dem`, made: true }],
    failed: [{ path: anzio, why: `${anzio} could not be read: gone` }],
    cancelled: false,
    stopped: null,
  });
  await expect(status(page)).toHaveText(/^1 demo copied and checked in \d+\.\d s, 1 not copied \(see the list\)\.$/);
  await expect(rows(page).nth(0)).toContainText('Not copied: D:\\Demos\\league\\anzio.dem could not be read: gone');
  await expect(rows(page).filter({ hasText: 'flash.dem' }).locator('.backup-state')).toHaveText('Backed up');
  await expect(page.locator('#backup-copy-btn')).toHaveText('Back Up 1 Demo');
  expect(await calls(page, 'copy_demo_backups')).toEqual([{ demos: [flash, anzio], folders: [DEMOS], backup: CLOUD }]);
});

test('Cancel says so until the job ends, and what was finished stays', async ({ page }) => {
  await openTab(page);
  await check(page);
  await page.click('#backup-copy-btn');
  await page.click('#backup-cancel-btn');
  await expect(status(page)).toHaveText('Cancelling…');
  await page.evaluate(() => window.__mockEmit('demo_backup_copy_progress', { step: 'copying', file: 'a.dem', demo: 1, demos: 2, done_bytes: 1, total_bytes: 2 }));
  await expect(status(page)).toHaveText('Cancelling…');
  expect(await calls(page, 'cancel_demo_backup')).toHaveLength(1);
  await finish(page, 'Copy', { copied: [], failed: [], cancelled: true, stopped: null });
  await expect(status(page)).toHaveText('Cancelled. Nothing was copied.');
  await expect(page.locator('#backup-copy-btn')).toHaveText('Back Up 2 Demos');
});

test('with a backup folder not connected, Back Up asks first', async ({ page }) => {
  await openTab(page, { states: [connected(USB)] });
  await check(page, found(FOUND, { missing_backups: [CLOUD] }));
  await expect(status(page)).toContainText(`Not connected, so not checked: ${CLOUD}.`);
  await expect(page.locator('#backup-target-wrap')).toBeHidden();
  await page.click('#backup-copy-btn');
  await expect(page.locator('#themed-confirm-message')).toContainText("isn't connected");
  await page.click('#themed-confirm-cancel-btn');
  expect(await calls(page, 'copy_demo_backups')).toEqual([]);
});

test('a check that fails says why, and a changed folder empties the list', async ({ page }) => {
  await openTab(page);
  await page.click('#backup-check-btn');
  await page.evaluate(() => window.__failCheck('D:\\Demos is inside the backup folder D:\\'));
  await expect(status(page)).toHaveText('D:\\Demos is inside the backup folder D:\\');
  await check(page);
  await expect(rows(page)).toHaveCount(4);
  await page.locator('#backup-folder-list li', { hasText: 'My Drive' }).locator('button').click();
  await expect(rows(page)).toHaveText(['Add your folders and click Check Backups.']);
  await expect(page.locator('#backup-copy-btn')).toBeDisabled();
});
