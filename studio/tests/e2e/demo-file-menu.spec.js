// The right-click menu of a demo listed outside the queue (demo_file_menu.js,
// #1111), in the real app shell: the Demo Auditor's lists and the
// needs-attention window. The Analyzer's list is in analyzer-tree.spec.js.
import { test, expect, waitForBoot } from './fixtures.js';

test.use({ permissions: ['clipboard-read', 'clipboard-write'] });

const QUEUED = 'D:\\demos\\queued.dem';
const LISTED = 'D:\\demos\\listed.dem';

test.beforeEach(async ({ page }) => {
  await page.addInitScript(({ QUEUED, LISTED }) => {
    // Two copies of it, one that is in the queue under the path Windows' own way to write it.
    const audited = [{ path: `\\\\?\\${QUEUED}`, in_use: 'queue' }, { path: `\\\\?\\${LISTED}`, in_use: null }];
    const damaged = {
      name: 'queued.dem', path: QUEUED, file_key: '100-k1', map_name: 'dod_anzio', is_pov: true, local_player_index: 1, tickrate: 100,
      damage: { read_up_to_secs: 600 }, streaks: [{
        player_index: 1, start_tick: 1000, end_tick: 1500, kill_count: 3, kills: [], timeline_string: 'streak', source_demo: QUEUED,
      }],
    };
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [], target_drives: [], render_export_dirs: [] }),
      'plugin:dialog|open': () => 'D:\\demos',
      scan_directory: () => ({ demos: [damaged], unchanged: 0, copies: [], cancelled: false }),
      queue_match_groups: () => ({ demos: [], matches: [], split_halves: [] }),
      scan_demo_folders: () => [],
      files_exist: ({ paths }) => paths.map(() => true),
      locate_missing_demos: ({ demos }) => demos.map(({ path }) => ({ path, candidate: null })),
      run_demo_audit: () => ({ groups: [{ size: 1048576, header_hash: 1, files: audited }], demos: 2, cancelled: false }),
      find_multi_map_demos_cmd: () => [{ path: LISTED, size_bytes: 1048576, maps: ['dod_anzio', 'dod_flash'], source: 'signon', split_files: [null, null] }],
      demo_map_segments: () => [],
      demo_rename_list: () => [{ path: LISTED, file_name: 'listed.dem', map: 'dod_anzio', modified_unix_secs: 1, demo_type: 'pov', name: 'stealth', kills: 3, deaths: 1, side: 'Axis', teams: [], error: null }],
      find_damaged_demos_cmd: () => [{ path: LISTED, size_bytes: 1048576, first_hole: { after_secs: 39.2, byte_offset: 10, bytes_unread: 20 }, repaired: null }],
      find_protocol47_demos_cmd: () => ({ old: [{ path: LISTED, size_bytes: 1048576, twin: null, unrelated_p48: null }], converted: [] }),
      analyze_demo_full: () => new Promise(() => {}),
    };
  }, { QUEUED, LISTED });
  await page.goto('/index.html');
  await waitForBoot(page);
});

const menu = (page) => page.locator('.context-menu');
const item = (page, label) => menu(page).getByRole('menuitem', { name: label, exact: true });
const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c).map((i) => i.args), cmd);

/** A right click once the page is still: a menu closes when it scrolls. */
async function rightClick(page, node, options = {}) {
  await node.scrollIntoViewIfNeeded();
  await page.evaluate(() => new Promise((resolve) => { requestAnimationFrame(() => requestAnimationFrame(resolve)); }));
  await node.click({ button: 'right', ...options });
}

async function openAuditor(page, tab) {
  await page.locator('.nav-tab-btn[data-nav="demo-auditor"]').click();
  // Duplicates shows a list of folders in this box's place, and follows it.
  await page.locator('.auditor-tab-btn[data-auditor-tab="split"]').click();
  await page.locator('#audit-target-folder-input').fill('D:\\demos');
  await page.locator(`.auditor-tab-btn[data-auditor-tab="${tab}"]`).click();
}

/** Adds queued.dem to the queue through + Add Folder. */
async function fillQueue(page) {
  await page.evaluate(() => document.querySelector('#add-folder-btn').click());
  await expect(page.locator('#master-demo-table-body tr', { hasText: 'queued.dem' })).toBeVisible();
}

for (const { tab, start, row } of [
  { tab: 'split', start: '#split-find-btn', row: '#split-list .split-demo' },
  { tab: 'rename', start: '#rename-list-btn', row: '#rename-body tr' },
  { tab: 'repair', start: '#repair-find-btn', row: '#repair-body tr' },
  { tab: 'repair', start: '#repair-find-btn', row: '#p47-body tr' },
]) {
  test(`a right click on a demo in ${row} opens its menu, for that demo`, async ({ page }) => {
    await openAuditor(page, tab);
    await page.locator(start).click();
    // Not the row that an empty table has.
    const demo = page.locator(`${row}[data-demo-path]`);
    await rightClick(page, demo, { position: { x: 60, y: 10 } });
    await expect(menu(page)).toHaveAccessibleName('Actions for listed.dem');
    await expect(menu(page).getByRole('menuitem')).toHaveText([
      'Open in Demo Analyzer', 'Add to Queue', 'Open Folder in Explorer', 'Copy Demo Name', 'Copy Path',
    ]);
    await expect(demo).toHaveClass(/context-target/);
    await item(page, 'Copy Path').click();
    await expect(demo).not.toHaveClass(/context-target/);
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(LISTED);
  });
}

test('in Split Maps, a map that is saved already has the menu of its own file', async ({ page }) => {
  await page.evaluate(() => {
    const find = window.__mockInvokeHandlers.find_multi_map_demos_cmd;
    window.__mockInvokeHandlers.find_multi_map_demos_cmd = () => find().map((demo) => ({ ...demo, split_files: ['listed_split1.dem', null] }));
  });
  await openAuditor(page, 'split');
  await page.locator('#split-find-btn').click();
  await rightClick(page, page.locator('#split-list tr[data-map="0"] .split-map-name'));
  await expect(menu(page)).toHaveAccessibleName('Actions for listed_split1.dem');
  await page.keyboard.press('Escape');
  await rightClick(page, page.locator('#split-list tr[data-map="1"] .split-map-name'));
  await expect(menu(page)).toHaveAccessibleName('Actions for listed.dem');
});

test('in Duplicates each copy has its own menu, and one in the queue is not added again', async ({ page }) => {
  await fillQueue(page);
  await openAuditor(page, 'duplicates');
  await page.locator('#run-audit-btn').click();
  const copy = (name) => page.locator('#audit-results-body tr.audit-file-row', { hasText: name });
  await rightClick(page, copy('queued.dem').locator('.audit-file-path'));
  await expect(item(page, 'Add to Queue')).toHaveAttribute('aria-disabled', 'true');
  await expect(item(page, 'Add to Queue')).toHaveAttribute('title', 'This demo is in the queue already.');
  await page.keyboard.press('Escape');
  await rightClick(page, copy('listed.dem').locator('.audit-file-path'));
  await item(page, 'Open Folder in Explorer').click();
  await expect.poll(() => calls(page, 'reveal_in_explorer')).toEqual([{ path: LISTED }]);
});

test('Add to Queue scans that demo, and says so on the page', async ({ page }) => {
  await openAuditor(page, 'repair');
  await page.locator('#repair-find-btn').click();
  await rightClick(page, page.locator('#repair-body .repair-name'));
  await item(page, 'Add to Queue').click();
  await expect(page.locator('.toast', { hasText: 'Adding listed.dem to the queue.' })).toBeVisible();
  await expect.poll(async () => (await calls(page, 'scan_directory')).map((args) => args.paths)).toEqual([[LISTED]]);
});

test('Shift+F10 on a row\'s tick opens the menu on its first item, and Esc goes back to the tick', async ({ page }) => {
  await openAuditor(page, 'rename');
  await page.locator('#rename-list-btn').click();
  const tick = page.locator('#rename-body input[type="checkbox"]');
  await tick.focus();
  await page.keyboard.press('Shift+F10');
  await expect(menu(page).locator('.context-menu-item.active')).toHaveText('Open in Demo Analyzer');
  await page.keyboard.press('Escape');
  await expect(tick).toBeFocused();
  await expect(tick).toBeChecked();
});

test('from the needs-attention window, the Analyzer opens and the window is gone', async ({ page }) => {
  await fillQueue(page);
  await page.locator('#queue-attention-review-btn').click();
  await rightClick(page, page.locator('.queue-attention-row .queue-attention-demo'));
  await expect(menu(page)).toHaveAccessibleName('Actions for queued.dem');
  await item(page, 'Open in Demo Analyzer').click();
  await expect(page.locator('#queue-attention-modal')).toBeHidden();
  await expect(page.locator('#pane-demo-analyzer')).toBeVisible();
  await expect.poll(() => calls(page, 'analyze_demo_full')).toHaveLength(1);
});

test('the needs-attention window stays when the file is gone', async ({ page }) => {
  await fillQueue(page);
  await page.locator('#queue-attention-review-btn').click();
  await page.evaluate(() => { window.__mockInvokeHandlers.files_exist = ({ paths }) => paths.map(() => false); });
  await rightClick(page, page.locator('.queue-attention-row .queue-attention-demo').first());
  await item(page, 'Open in Demo Analyzer').click();
  await expect(page.locator('.toast', { hasText: 'queued.dem' })).toBeVisible();
  await expect(page.locator('#queue-attention-modal')).toBeVisible();
  expect(await calls(page, 'analyze_demo_full')).toEqual([]);
});
