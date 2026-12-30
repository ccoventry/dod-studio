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
  demo('avalanche.dem', [{ path: `${USB}\\Demos\\league\\avalanche.dem`, likeness: 'whole' }]),
  demo('flash.dem'),
  demo('kalt.dem', [{ path: `${CLOUD}\\old name.dem`, likeness: 'size_only' }]),
  demo('anzio.dem'),
];
const connected = (path, gb = 200) => ({ path, exists: true, free_bytes: gb * 1024 * MB, kept_free_bytes: 1024 * MB });

/** Opens the tab with saved folders and a backend that answers at once, but
 *  for the check and the copy, which the test ends, and the backup folders in
 *  `silent`, which never answer. */
async function openTab(page, { folders = [DEMOS], backups = [USB, CLOUD], states = [connected(USB), connected(CLOUD, 41)], picked = null, silent = [] } = {}) {
  await page.addInitScript(({ folders, backups, states, picked, silent }) => {
    const held = (name) => () => new Promise((resolve, reject) => {
      window[`__finish${name}`] = resolve;
      window[`__fail${name}`] = reject;
    });
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [], backup_demo_folders: folders, backup_folders: backups }),
      'plugin:dialog|open': () => picked,
      demo_backup_folders: ({ folders: asked }) => (asked.some((f) => silent.includes(f)) ? new Promise(() => {}) : asked.map((path) => states.find((s) => s.path === path) ?? { path, exists: false, free_bytes: null })),
      scan_demo_backups: held('Check'),
      copy_demo_backups: held('Copy'),
      compare_demo_backups: held('Compare'),
    };
  }, { folders, backups, states, picked, silent });
  await page.goto('/index.html');
  await waitForBoot(page);
  // The drives are left alone until the tab is shown.
  expect(await calls(page, 'demo_backup_folders')).toEqual([]);
  await page.locator('.nav-tab-btn[data-nav="demo-auditor"]').click();
  await page.locator('[data-auditor-tab="backups"]').click();
}

const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c).map((i) => i.args), cmd);
const finish = (page, name, answer) => page.evaluate(([n, a]) => window[`__finish${n}`](a), [name, answer]);
const found = (demos, more = {}) => ({ demos, missing_folders: [], missing_backups: [], left_out: [], unread_backups: [], same_drive: [], cancelled: false, ...more });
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
  await expect(status(page)).toHaveText('4 demos: 1 backed up, 2 not backed up, 1 size match. 160.0 MB to copy, 200.00 GB free.');
  await expect(page.locator('#footer-audit-summary')).toHaveText('Demos checked: 4 | Backed up: 1 | Size match: 1 | Not backed up: 2');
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

/** Holds the answers to "is this folder there" from now on; the test sends
 *  them with `answerFolders`, by the question's place. */
const holdFolders = (page) => page.evaluate(() => {
  window.__folderAnswers = [];
  window.__mockInvokeHandlers.demo_backup_folders = () => new Promise((resolve) => { window.__folderAnswers.push(resolve); });
});
const answerFolders = (page, i, states) => page.evaluate(([n, a]) => window.__folderAnswers[n](a), [i, states]);

test('the result shows while a backup folder is still being asked', async ({ page }) => {
  await openTab(page);
  await holdFolders(page);
  await check(page);
  await expect(rows(page)).toHaveCount(4);
  await expect(status(page)).toContainText('4 demos: 1 backed up');
  await expect(page.locator('#backup-cancel-btn')).toBeDisabled();
  await answerFolders(page, 0, [connected(USB, 7)]);
  await expect(status(page)).toContainText('160.0 MB to copy, 7.00 GB free.');
});

test('a network drive that is off holds up no other folder', async ({ page }) => {
  await openTab(page, { silent: [CLOUD] });
  await check(page);
  await expect(page.locator('#backup-copy-btn')).toBeEnabled();
  await expect(page.locator('#backup-folder-list')).toContainText('200.00 GB free');
});

test('the picked folder is the target again once its drive is back', async ({ page }) => {
  await openTab(page);
  await page.selectOption('#backup-target', CLOUD);
  await holdFolders(page);
  const reopen = async () => {
    for (const tab of ['split', 'backups']) await page.locator(`[data-auditor-tab="${tab}"]`).click();
  };
  await reopen();
  await answerFolders(page, 1, [{ path: CLOUD, exists: false, free_bytes: null }]);
  await expect(page.locator('#backup-target-wrap')).toBeHidden();
  await reopen();
  await answerFolders(page, 3, [connected(CLOUD)]);
  await expect(page.locator('#backup-target')).toHaveValue(CLOUD);
});

test('while no drive has answered, Back Up says Studio is still looking', async ({ page }) => {
  await openTab(page, { silent: [USB, CLOUD] });
  await check(page);
  await expect(page.locator('#backup-copy-btn')).toBeDisabled();
  await expect(page.locator('#backup-copy-btn')).toHaveAttribute('title', 'Still looking for the backup folders…');
});

test('an older answer about the folders never replaces a newer one', async ({ page }) => {
  await openTab(page, { backups: [USB] });
  await expect(page.locator('#backup-target-wrap')).toBeHidden();
  await expect(page.locator('#backup-folder-list')).toContainText('200.00 GB free');
  await holdFolders(page);
  for (const tab of ['split', 'backups', 'split', 'backups']) await page.locator(`[data-auditor-tab="${tab}"]`).click();
  await page.waitForFunction(() => window.__folderAnswers.length === 2);
  await answerFolders(page, 1, [connected(USB, 5)]);
  await expect(page.locator('#backup-folder-list')).toContainText('5.00 GB free');
  await answerFolders(page, 0, [connected(USB, 9)]);
  await expect(page.locator('#backup-folder-list')).toContainText('5.00 GB free');
});

test('a folder list keeps the focus when its drives answer, and names each Remove', async ({ page }) => {
  await openTab(page);
  await holdFolders(page);
  for (const tab of ['split', 'backups']) await page.locator(`[data-auditor-tab="${tab}"]`).click();
  const remove = page.getByRole('button', { name: `Remove ${CLOUD}` });
  await remove.focus();
  await answerFolders(page, 1, [connected(CLOUD, 3)]);
  await expect(page.locator('#backup-folder-list')).toContainText('3.00 GB free');
  await expect(remove).toBeFocused();
});

test('a cancel that does not get through can be pressed again', async ({ page }) => {
  await openTab(page);
  await check(page);
  await page.click('#backup-copy-btn');
  await page.evaluate(() => { window.__mockInvokeHandlers.cancel_demo_backup = () => false; });
  await page.click('#backup-cancel-btn');
  await expect(page.locator('#backup-cancel-btn')).toBeEnabled();
  await page.evaluate(() => window.__mockEmit('demo_backup_copy_progress', { step: 'copying', file: 'a.dem', demo: 2, demos: 2, done_bytes: 1, total_bytes: 2 }));
  await expect(status(page)).toContainText('Copying 2 of 2');
  await page.evaluate(() => { window.__mockInvokeHandlers.cancel_demo_backup = () => true; });
  await page.click('#backup-cancel-btn');
  await expect(status(page)).toHaveText('Cancelling…');
  await expect(page.locator('#backup-cancel-btn')).toBeDisabled();
});

test('size matches are copied too once their box is ticked', async ({ page }) => {
  await openTab(page);
  await expect(page.locator('#backup-size-too-wrap')).toBeHidden();
  await check(page);
  await page.check('#backup-size-too');
  await expect(page.locator('#backup-copy-btn')).toHaveText('Back Up 3 Demos');
  await expect(status(page)).toContainText('240.0 MB to copy');
  await page.click('#backup-copy-btn');
  await expect.poll(async () => (await calls(page, 'copy_demo_backups')).at(-1)?.demos).toEqual([FOUND[1], FOUND[2], FOUND[3]].map((d) => d.path));
});

test('folders the check left out are named', async ({ page }) => {
  await openTab(page);
  await check(page, found(FOUND, { left_out: ['a', 'b', 'c', 'd', 'e'].map((n) => `${DEMOS}\\${n}`) }));
  await expect(status(page)).toContainText('Not looked in (links, or folders Studio can\'t open): D:\\Demos\\a, D:\\Demos\\b, D:\\Demos\\c and 2 more.');
});

test('what the check could not look at stays named after a backup', async ({ page }) => {
  await openTab(page);
  await check(page, found(FOUND, { left_out: [`${DEMOS}\\shut`], unread_backups: [`${USB}\\bad.dem`], same_drive: [USB] }));
  const warnings = `Not looked in (links, or folders Studio can't open): ${DEMOS}\\shut. Couldn't be read, so not counted as backups: ${USB}\\bad.dem.`;
  const sameDrive = `${USB} is on the same drive as the demos, so a drive that fails takes both.`;
  await expect(status(page)).toContainText(`${warnings} ${sameDrive}`);
  await expect(status(page)).toContainText('1 size match. 160.0 MB to copy');
  await page.click('#backup-copy-btn');
  await finish(page, 'Copy', { copied: [{ from: FOUND[1].path, to: `${USB}\\Demos\\flash.dem`, made: true }], failed: [], cancelled: false, stopped: null });
  await expect(status(page)).toContainText('1 demo copied and checked');
  await expect(status(page)).toContainText(`${warnings} ${sameDrive}`);
});

test('a copy that only looks right is backed up once it was compared in full', async ({ page }) => {
  await openTab(page);
  await check(page);
  await expect(page.locator('#backup-compare-btn')).toBeHidden();
  const looks = (name) => demo(name, [{ path: `${USB}\\league\\${name}`, likeness: 'ends' }]);
  await check(page, found([looks('flash.dem'), looks('kalt.dem')]));
  await expect(rows(page).locator('.backup-state')).toHaveText(['Looks backed up', 'Looks backed up']);
  await expect(status(page)).toContainText('2 demos: 0 backed up, 0 not backed up, 2 look backed up.');
  await expect(page.locator('#backup-copy-btn')).toBeDisabled();
  await page.getByRole('button', { name: 'Compare 2 Demos in Full' }).click();
  await expect(page.locator('#backup-check-btn')).toBeDisabled();
  await page.evaluate((mb) => window.__mockEmit('demo_backup_compare_progress', { file: 'flash.dem', demo: 1, demos: 2, done_bytes: 40 * mb, total_bytes: 160 * mb }), MB);
  await expect(status(page)).toContainText('Comparing 1 of 2 in full: 40.0 MB of 160.0 MB');
  const [flash, kalt] = [looks('flash.dem'), looks('kalt.dem')];
  await finish(page, 'Compare', {
    compared: [
      { demo: flash.path, copy: flash.copies[0].path, found: 'same', read_whole_at: 1, why: null },
      { demo: kalt.path, copy: kalt.copies[0].path, found: 'different', read_whole_at: 1, why: 'Keep both until you know which.' },
    ],
    failed: [],
    in_cloud: [],
    cancelled: false,
    stopped: null,
  });
  await expect(status(page)).toHaveText(/^Compared in full in \d+\.\d s: 1 demo is backed up, 1 copy is no backup \(see the list\)\.$/);
  await expect(rows(page).locator('.backup-state')).toHaveText(['Not backed up', 'Backed up']);
  await expect(rows(page).nth(0).locator('.backup-failed')).toHaveText('Keep both until you know which.');
  await expect(page.locator('#backup-compare-btn')).toBeHidden();
  await expect(page.locator('#backup-copy-btn')).toHaveText('Back Up 1 Demo');
  expect(await calls(page, 'compare_demo_backups')).toEqual([{
    demos: [flash, kalt].map((d) => ({ demo: d.path, copies: [d.copies[0].path] })), folders: [DEMOS], backups: [USB, CLOUD], again: false,
  }]);
});

test('a backed up demo gives the day, and its backups can be read again', async ({ page }) => {
  await openTab(page);
  const copy = (folder, name, at) => ({ path: `${folder}\\${name}`, likeness: 'whole', read_whole_at: at });
  const flash = demo('flash.dem', [copy(USB, 'flash.dem', 86400 * 400), copy(CLOUD, 'flash.dem', 86400 * 700)]);
  const kalt = demo('kalt.dem', [copy(USB, 'kalt.dem', 86400 * 400)]);
  const day = (at) => page.evaluate((s) => `as of ${new Date(s * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' })}`, at);
  await check(page, found([flash, kalt, demo('looks.dem', [{ path: `${USB}\\looks.dem`, likeness: 'ends' }])]));
  await expect(rows(page).locator('.backup-read-on')).toHaveText([await day(86400 * 700), await day(86400 * 400)]);
  await page.getByRole('button', { name: 'Read 3 Backups Again' }).click();
  await expect(page.locator('#backup-again-btn')).toBeDisabled();
  await page.evaluate((mb) => window.__mockEmit('demo_backup_compare_progress', { file: 'flash.dem', demo: 1, demos: 2, done_bytes: 40 * mb, total_bytes: 160 * mb }), MB);
  await expect(status(page)).toContainText('Reading demo 1 of 2 and its backups again: 40.0 MB of 160.0 MB');
  const same = (d, i) => ({ demo: d.path, copy: d.copies[i].path, found: 'same', read_whole_at: 86400 * 900, why: null });
  await finish(page, 'Compare', {
    compared: [same(flash, 0), same(flash, 1), { ...same(kalt, 0), found: 'different', why: 'The copy was damaged on its drive.' }],
    failed: [], in_cloud: [], cancelled: false, stopped: null,
  });
  await expect(status(page)).toHaveText(/^Read again in \d+\.\d s: 2 backups are still good, 1 copy can't be counted on \(see the list\)\.$/);
  await expect(rows(page).locator('.backup-state')).toHaveText(['Not backed up', 'Looks backed up', 'Backed up']);
  await expect(rows(page).nth(0).locator('.backup-failed')).toHaveText('The copy was damaged on its drive.');
  await expect(rows(page).locator('.backup-read-on')).toHaveText([await day(86400 * 900)]);
  await expect(page.locator('#backup-again-btn')).toHaveText('Read 2 Backups Again');
  expect(await calls(page, 'compare_demo_backups')).toEqual([{
    demos: [flash, kalt].map((d) => ({ demo: d.path, copies: d.copies.map((c) => c.path) })), folders: [DEMOS], backups: [USB, CLOUD], again: true,
  }]);
});

test('a full read ends with a check, and the list shows what that found', async ({ page }) => {
  await openTab(page);
  const good = { path: `${USB}\\flash.dem`, why: 'Keep that copy.', is_good: true };
  await check(page, found([demo('flash.dem', [], { went_bad: true, no_backup: [good] })]));
  await page.getByRole('button', { name: 'Read 1 Backup Again' }).click();
  await page.evaluate(() => window.__mockEmit('demo_backup_scan_progress', { folders: 3, total: 8, done: 2, current: '' }));
  await expect(status(page)).toContainText('Comparing demos: 2 / 8');
  const repaired = demo('flash.dem', [{ path: good.path, likeness: 'whole', read_whole_at: 86400 * 900 }], { no_backup: [] });
  await finish(page, 'Compare', {
    compared: [{ demo: repaired.path, copy: good.path, found: 'same', read_whole_at: 86400 * 900, why: null }],
    failed: [], in_cloud: [], went_bad: [], changed: [], cancelled: false, stopped: null, checked: found([repaired]),
  });
  await expect(status(page)).toHaveText(/^Read again in \d+\.\d s: 1 backup is still good\.$/);
  await expect(rows(page).locator('.backup-state')).toHaveText('Backed up');
  await expect(rows(page).locator('.backup-failed')).toHaveCount(0);
});

test('a copy that an earlier compare found different is still named after a new check', async ({ page }) => {
  await openTab(page);
  await check(page, found([demo('flash.dem', [], { no_backup: [{ path: `${USB}\\flash.dem`, why: `\\\\?\\${USB}\\flash.dem: keep both until you know which.` }] })]));
  await expect(rows(page).locator('.backup-state')).toHaveText('Not backed up');
  await expect(rows(page).locator('.backup-failed')).toHaveText(`${USB}\\flash.dem: keep both until you know which.`);
});

test('a demo that went bad is named after a new check, and backed up only when asked', async ({ page }) => {
  await openTab(page);
  const copy = { path: `${USB}\\flash.dem`, likeness: 'ends' };
  const told = { path: copy.path, why: 'Keep that copy.', is_good: true };
  await check(page, found([
    demo('flash.dem', [copy], { went_bad: true, no_backup: [told] }),
    demo('kalt.dem', [], { went_bad: true }),
  ]));
  await expect(status(page)).toContainText('2 demos: 0 backed up, 2 not backed up (2 went bad).');
  await expect(rows(page).locator('.backup-state')).toHaveText(['Not backed up', 'Not backed up']);
  await expect(rows(page).nth(0).locator('.backup-failed')).toHaveText('Keep that copy.');
  await expect(rows(page).nth(1).locator('.backup-failed')).toContainText('This demo is not what it was');
  await expect(page.locator('#backup-compare-btn')).toHaveText('Compare 1 Demo in Full');
  await expect(page.locator('#backup-copy-btn')).toHaveText('Back Up 1 Demo');
  await page.click('#backup-copy-btn');
  await expect(page.locator('#themed-confirm-message')).toContainText('no good copy is in the backup folders');
});

test('a place that was not compared in full says so beside one that was', async ({ page }) => {
  await openTab(page);
  const copies = [{ path: `${USB}\\a.dem`, likeness: 'whole', read_whole_at: 1 }, { path: `${CLOUD}\\a.dem`, likeness: 'ends' }];
  await check(page, found([demo('a.dem', copies)]));
  await expect(rows(page).locator('.backup-state')).toHaveText('Backed up');
  await expect(rows(page).locator('td').last()).toHaveText(`${copies[0].path}${copies[1].path}Not compared in full`);
});

test('a match that may be the demo itself is no backup', async ({ page }) => {
  await openTab(page);
  const itself = { path: `${USB}\\league\\flash.dem`, likeness: 'whole', read_whole_at: null, may_be_demo: true };
  await check(page, found([demo('flash.dem', [itself])]));
  await expect(rows(page).locator('.backup-state')).toHaveText('Not sure');
  await expect(page.locator('#backup-copy-btn')).toHaveText('Back Up 1 Demo');
  await expect(status(page)).toContainText('1 demo: 0 backed up, 0 not backed up, 1 not sure.');
});

test('a drive unplugged after the check is named', async ({ page }) => {
  await openTab(page, { backups: [USB] });
  await check(page);
  await page.evaluate((path) => { window.__mockInvokeHandlers.demo_backup_folders = () => [{ path, exists: false, free_bytes: null }]; }, USB);
  for (const tab of ['split', 'backups']) await page.locator(`[data-auditor-tab="${tab}"]`).click();
  await expect(status(page)).toContainText(`Not connected any more: ${USB}.`);
});

// The folder is connected by the time Back Up is pressed: it was still never
// looked in.
test('with a backup folder the check could not reach, Back Up asks first', async ({ page }) => {
  await openTab(page);
  await check(page, found(FOUND, { missing_backups: [CLOUD] }));
  await expect(status(page)).toContainText(`Not connected, so not checked: ${CLOUD}.`);
  await page.click('#backup-copy-btn');
  await expect(page.locator('#themed-confirm-message')).toContainText("didn't look in");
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
