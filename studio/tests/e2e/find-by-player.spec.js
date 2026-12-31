// Find by Player (#2061): the Capture queue's + Find by Player button and its
// window, booted in the real app shell (index.html + main.js) so the wiring
// to the queue and the pinned folders is covered too.
import { test, expect, waitForBoot } from './fixtures.js';

const MB = 1024 * 1024;

const MATCHES = [
  {
    path: 'E:\\new\\mine_pov.dem', copies: ['F:\\copies\\mine_pov.dem'], key: '300-aaa', kind: 'recorded',
    demoType: 'POV', map: 'dod_anzio', lengthSecs: 1500, recorderName: 'm00cat', hltvName: null, playerName: 'm00cat',
  },
  {
    path: 'E:\\new\\match_hltv.dem', copies: [], key: '400-bbb', kind: 'inHltv',
    demoType: 'HLTV', map: 'dod_avalanche', lengthSecs: null, recorderName: null, hltvName: 'Philly HLTV', playerName: 'dicE m00cat',
  },
  {
    // Held by the project under another name: same key as its queued demo.
    path: 'E:\\new\\renamed.dem', copies: [], key: '500-ccc', kind: 'recorded',
    demoType: 'POV', map: 'dod_flash', lengthSecs: 600, recorderName: 'm00cat', hltvName: null, playerName: 'm00cat',
  },
];

const OUTCOME = {
  matches: MATCHES, demosFound: 40, copiesSkipped: 1, fromCache: 30, readNow: 8, inCloud: 0,
  unreadable: 0, unreadableExamples: [], cancelled: false, elapsedMs: 900,
};

test.beforeEach(async ({ page }) => {
  await page.addInitScript(({ outcome }) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders_reviewed: true, pinned_folders: ['D:\\pinned'] }),
      // The search waits for the test to finish it.
      find_demos_by_player: () => new Promise((resolve) => { window.__finishSearch = () => resolve(outcome); }),
      scan_directory: () => ({ demos: [], unchanged: 0, copies: [], cancelled: false }),
      queue_match_groups: () => ({ demos: [], matches: [] }),
      'plugin:dialog|open': () => 'G:\\more demos',
    };
  }, { outcome: OUTCOME });
  await page.goto('/index.html');
  await waitForBoot(page);
});

const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c), cmd);

test('the button sits beside + Add Folder and opens with the pinned folders', async ({ page }) => {
  const button = page.locator('#find-by-player-btn');
  await expect(button).toHaveText('+ Find by Player');
  // Beside + Add Folder in the queue's scan panel.
  expect(await page.evaluate(() => document.querySelector('#add-folder-btn').nextElementSibling.id)).toBe('find-by-player-btn');

  await button.click();
  await expect(page.locator('#find-by-player-modal')).toBeVisible();
  await expect(page.locator('#find-by-player-folders li')).toHaveText(['×D:\\pinned']);
});

test('Tab stays in the window, and Esc closes it and gives the focus back (part of #2273)', async ({ page }) => {
  const modal = page.locator('#find-by-player-modal');
  const button = page.locator('#find-by-player-btn');
  const close = page.locator('#find-by-player-close-btn');
  await button.click();
  await expect(page.locator('#find-by-player-query')).toBeFocused();
  await close.focus();
  await page.keyboard.press('Tab');
  await expect(page.locator('#find-by-player-query')).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(close).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(modal).toBeHidden();
  await expect(button).toBeFocused();
  await button.click();
  await close.click();
  await expect(modal).toBeHidden();
  await expect(button).toBeFocused();
});

test('a search sends the SteamID64, the kinds and the folders, shows progress, then lists what it found', async ({ page }) => {
  await page.locator('#find-by-player-btn').click();
  await page.locator('#find-by-player-add-folder-btn').click();
  await expect(page.locator('#find-by-player-folders li')).toHaveCount(2);
  await page.locator('#find-by-player-query').fill('STEAM_0:1:6155141');
  await page.locator('#find-by-player-search-btn').click();

  const [call] = await calls(page, 'find_demos_by_player');
  expect(call.args.request).toEqual({
    folders: ['D:\\pinned', 'G:\\more demos'],
    query: { kind: 'steamId', value: '76561197972576011' },
    kinds: ['recorded', 'inHltv'],
    readCloudOnly: false,
  });
  await expect(page.locator('#find-by-player-search-btn')).toBeDisabled();
  await expect(page.locator('#find-by-player-cancel-btn')).toBeEnabled();
  await expect(page.locator('#find-by-player-progress')).toBeVisible();

  await page.evaluate((mb) => window.__mockEmit('player_search_progress', {
    step: 'reading', demosFound: 40, done: 2, total: 8, bytesDone: 100 * mb, bytesTotal: 400 * mb,
  }), MB);
  await expect(page.locator('#find-by-player-status')).toHaveText('Reading demos 2 / 8 (100 of 400 MB)');
  await expect(page.locator('#find-by-player-progress .progress-bar-fill')).toHaveAttribute('style', /width: 25%/);

  await page.evaluate(() => window.__finishSearch());
  const rows = page.locator('#find-by-player-body tr');
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(0)).toContainText('mine_pov.dem (+1 copy)');
  await expect(rows.nth(0)).toContainText('25:00');
  await expect(rows.nth(0).locator('td').nth(1)).toHaveText('POV');
  await expect(rows.nth(1).locator('td').nth(1)).toHaveText('HLTV');
  await expect(page.locator('#find-by-player-table th')).toHaveText(['', 'Type', 'Map', 'Length', 'Their name', 'File', 'In project', 'Same match']);
  await expect(rows.nth(1)).toContainText('?');
  await expect(page.locator('#find-by-player-progress')).toBeHidden();
  await expect(page.locator('#find-by-player-status')).toContainText('3 demos found, 3 not in this project · 40 demos searched · 1 copy of the same demo skipped');
  // What the project lacks starts ticked.
  await expect(page.locator('#find-by-player-add-btn')).toHaveText('Add 3 demos to Project');
});

test('a demo the project holds under another name is marked and cannot be ticked', async ({ page }) => {
  await page.evaluate(() => {
    // The queue is main.js's; a scan is how a project's demos arrive.
    window.__mockInvokeHandlers.scan_directory = () => ({
      demos: [{
        name: 'old_name.dem', path: 'D:\\project\\old_name.dem', file_key: '500-ccc', map_name: 'dod_flash',
        is_pov: true, recorder_id: 'PLAYER_1', recorder_name: 'm00cat', local_player_index: 1, tickrate: 100, streaks: [],
      }],
      unchanged: 0, copies: [], cancelled: false,
    });
  });
  await page.evaluate(() => document.querySelector('#add-folder-btn').click());
  await expect(page.locator('#master-demo-table-body')).toContainText('old_name');

  await page.locator('#find-by-player-btn').click();
  await page.locator('#find-by-player-query').fill('m00cat');
  await page.locator('#find-by-player-search-btn').click();
  await page.evaluate(() => window.__finishSearch());

  const held = page.locator('#find-by-player-body tr', { hasText: 'renamed.dem' });
  await expect(held).toContainText('Yes');
  await expect(held.locator('input')).toBeDisabled();
  await expect(page.locator('#find-by-player-add-btn')).toHaveText('Add 2 demos to Project');
  const [call] = await calls(page, 'find_demos_by_player');
  expect(call.args.request.query).toEqual({ kind: 'name', value: 'm00cat' });
});

test('Add to Project scans the ticked demos into the queue and closes the window', async ({ page }) => {
  await page.locator('#find-by-player-btn').click();
  await page.locator('#find-by-player-query').fill('m00cat');
  await page.locator('#find-by-player-search-btn').click();
  await page.evaluate(() => window.__finishSearch());
  // Untick the HLTV demo, keep the two POV demos.
  await page.locator('#find-by-player-body tr', { hasText: 'match_hltv.dem' }).locator('input').uncheck();
  await expect(page.locator('#find-by-player-add-btn')).toHaveText('Add 2 demos to Project');

  await page.locator('#find-by-player-add-btn').click();

  await expect(page.locator('#find-by-player-modal')).toBeHidden();
  await expect.poll(async () => (await calls(page, 'scan_directory')).length).toBe(1);
  const [scan] = await calls(page, 'scan_directory');
  expect(JSON.stringify(scan.args)).toContain('mine_pov.dem');
  expect(JSON.stringify(scan.args)).toContain('renamed.dem');
  expect(JSON.stringify(scan.args)).not.toContain('match_hltv.dem');
});

test('Cancel asks the backend to stop', async ({ page }) => {
  await page.locator('#find-by-player-btn').click();
  await page.locator('#find-by-player-query').fill('m00cat');
  await page.locator('#find-by-player-search-btn').click();
  await page.locator('#find-by-player-cancel-btn').click();
  await expect(page.locator('#find-by-player-status')).toHaveText('Cancelling…');
  expect(await calls(page, 'cancel_player_search')).toHaveLength(1);
  await page.evaluate(() => window.__finishSearch());
  await expect(page.locator('#find-by-player-search-btn')).toBeEnabled();
});

test('a search that ends with the window closed says so, and Open shows its results', async ({ page }) => {
  await page.locator('#find-by-player-btn').click();
  await page.locator('#find-by-player-query').fill('m00cat');
  await page.locator('#find-by-player-search-btn').click();
  await page.locator('#find-by-player-close-btn').click();
  await expect(page.locator('#find-by-player-modal')).toBeHidden();

  await page.evaluate(() => window.__finishSearch());

  const toast = page.locator('.toast', { hasText: 'Find by Player is done: 3 demos found.' });
  await expect(toast).toBeVisible();
  await toast.getByRole('button', { name: 'Open' }).click();
  await expect(page.locator('#find-by-player-modal')).toBeVisible();
  await expect(page.locator('#find-by-player-body tr')).toHaveCount(3);
  await expect(page.locator('#find-by-player-status')).toContainText('3 demos found');
});

test('a search that fails with the window closed says so, and Open shows why', async ({ page }) => {
  await page.evaluate(() => {
    window.__mockInvokeHandlers.find_demos_by_player = () => new Promise((_, reject) => { window.__failSearch = () => reject('disk gone'); });
  });
  await page.locator('#find-by-player-btn').click();
  await page.locator('#find-by-player-query').fill('m00cat');
  await page.locator('#find-by-player-search-btn').click();
  await page.locator('#find-by-player-close-btn').click();

  await page.evaluate(() => window.__failSearch());

  const toast = page.locator('.toast', { hasText: 'The search failed: disk gone' });
  await expect(toast).toBeVisible();
  await toast.getByRole('button', { name: 'Open' }).click();
  await expect(page.locator('#find-by-player-modal')).toBeVisible();
  await expect(page.locator('#find-by-player-status')).toHaveText('The search failed: disk gone');
});

test('a search that ends with the window open shows no toast', async ({ page }) => {
  await page.locator('#find-by-player-btn').click();
  await page.locator('#find-by-player-query').fill('m00cat');
  await page.locator('#find-by-player-search-btn').click();
  await page.evaluate(() => window.__finishSearch());
  await expect(page.locator('#find-by-player-body tr')).toHaveCount(3);
  await expect(page.locator('.toast', { hasText: 'Find by Player' })).toHaveCount(0);
});

test('a search with nothing typed, no kind or no folder says what is missing and starts nothing', async ({ page }) => {
  await page.locator('#find-by-player-btn').click();
  await page.locator('#find-by-player-search-btn').click();
  await expect(page.locator('#find-by-player-status')).toHaveText('Type a SteamID or part of a name first.');

  await page.locator('#find-by-player-query').fill('m00cat');
  for (const box of await page.locator('.find-by-player-kind').all()) await box.uncheck();
  await page.locator('#find-by-player-search-btn').click();
  await expect(page.locator('#find-by-player-status')).toHaveText('Tick at least one kind of demo.');

  await page.locator('.find-by-player-kind[value="recorded"]').check();
  await page.locator('#find-by-player-folders .find-by-player-remove').click();
  await expect(page.locator('#find-by-player-folders li')).toHaveText(['No folders yet: add one.']);
  await page.locator('#find-by-player-search-btn').click();
  await expect(page.locator('#find-by-player-status')).toHaveText('Add at least one folder to search.');
  expect(await calls(page, 'find_demos_by_player')).toHaveLength(0);
});

test('Other POV names the recorder in a tooltip', async ({ page }) => {
  await page.evaluate(() => {
    window.__mockInvokeHandlers.find_demos_by_player = async () => ({
      matches: [{
        path: 'E:\\new\\gorilla_pov.dem', copies: [], key: '600-ddd', kind: 'inPov',
        demoType: 'POV', map: 'dod_anzio', lengthSecs: 900, recorderName: 'Gorilla', hltvName: null, playerName: 'm00cat',
      }],
      demosFound: 1, copiesSkipped: 0, fromCache: 1, readNow: 0, inCloud: 0, unreadable: 0, unreadableExamples: [], cancelled: false, elapsedMs: 5,
    });
  });
  await page.locator('#find-by-player-btn').click();
  await page.locator('#find-by-player-query').fill('m00cat');
  await page.locator('#find-by-player-search-btn').click();
  const type = page.locator('#find-by-player-body tr').first().locator('td').nth(1);
  await expect(type).toHaveText('Other POV');
  await expect(type).toHaveAttribute('title', 'Recorded by Gorilla');
  await expect(type).toHaveAttribute('tabindex', '0');
  await expect(type).toHaveAttribute('aria-label', 'Recorded by Gorilla');
  await expect(page.locator('#find-by-player-body input[type=checkbox]').first()).toHaveAccessibleName('Add gorilla_pov.dem to the project');
});

test('the header stays put, the buttons stay in view, and nothing scrolls sideways at 980 x 700', async ({ page }) => {
  await page.setViewportSize({ width: 980, height: 700 });
  const longName = 'a_very_long_demo_file_name_with_no_breaks_at_all_just_to_see_what_happens_in_the_file_column_2026_12_16_final_v2.dem';
  await page.evaluate((name) => {
    const many = Array.from({ length: 60 }, (_, i) => ({
      path: `E:\\new\\${i}_${name}`, copies: ['F:\\a.dem', 'F:\\b.dem'], key: `k${i}`, kind: i % 2 ? 'inPov' : 'recorded',
      demoType: 'POV', map: 'dod_some_very_long_map_name_b12', lengthSecs: 1500, recorderName: 'x', hltvName: null,
      playerName: "Allen's Angels //m00cat[^n]",
    }));
    window.__mockInvokeHandlers.find_demos_by_player = async () => ({
      matches: many, demosFound: 60, copiesSkipped: 0, fromCache: 60, readNow: 0, inCloud: 0, unreadable: 0, unreadableExamples: [], cancelled: false, elapsedMs: 5,
    });
  }, longName);
  await page.locator('#find-by-player-btn').click();
  await page.locator('#find-by-player-query').fill('m00cat');
  await page.locator('#find-by-player-search-btn').click();
  await expect(page.locator('#find-by-player-body tr')).toHaveCount(60);

  const wrap = page.locator('.find-by-player-table-wrap');
  // Only the table area scrolls: the window itself has no scroll bar, and no sideways one either.
  const sizes = await page.evaluate(() => {
    const modal = document.querySelector('.modal-content.find-by-player');
    const w = document.querySelector('.find-by-player-table-wrap');
    return {
      modalScrolls: modal.scrollHeight > modal.clientHeight + 1,
      wrapScrollsY: w.scrollHeight > w.clientHeight + 1,
      wrapScrollsX: w.scrollWidth > w.clientWidth + 1,
    };
  });
  expect(sizes).toEqual({ modalScrolls: false, wrapScrollsY: true, wrapScrollsX: false });

  // Every Type cell (Other POV is the widest) fits without clipping.
  const clipped = await page.evaluate(() => [...document.querySelectorAll('#find-by-player-body tr td:nth-child(2)')].filter((td) => td.scrollWidth > td.clientWidth).length);
  expect(clipped).toBe(0);

  // The three buttons are inside the viewport without scrolling the window.
  for (const id of ['select-new', 'add', 'close']) {
    const box = await page.locator(`#find-by-player-${id}-btn`).boundingBox();
    expect(box.y + box.height).toBeLessThanOrEqual(700);
  }
  // In project is visible inside the table's own box.
  const head = page.locator('#find-by-player-table th', { hasText: 'In project' });
  const headBox = await head.boundingBox();
  const wrapBox = await wrap.boundingBox();
  expect(headBox.x + headBox.width).toBeLessThanOrEqual(wrapBox.x + wrapBox.width + 1);

  // Scroll the rows: the header stays at the top of the table area.
  expect(await head.evaluate((el) => getComputedStyle(el).position)).toBe('sticky');
  await wrap.evaluate((el) => { el.scrollTop = el.scrollHeight; });
  const after = await head.boundingBox();
  const wrapAfter = await wrap.boundingBox();
  expect(Math.abs(after.y - wrapAfter.y)).toBeLessThanOrEqual(3);
});

test('a demo whose Split Maps pieces are in the project says so; with only some in, it stays tickable (#2076)', async ({ page }) => {
  const piece = (name, map) => ({
    name: `${name}.dem`, path: `D:\\project\\${name}.dem`, file_key: `9-${name}`, map_name: map, signon_maps: [map],
    is_pov: true, recorder_id: 'PLAYER_1', recorder_name: 'm00cat', local_player_index: 1, tickrate: 100, streaks: [],
  });
  const split = (stem, maps, path) => ({
    path, copies: [], key: `k-${stem}`, kind: 'recorded', demoType: 'POV', map: maps[0], maps,
    lengthSecs: 900, recorderName: 'm00cat', hltvName: null, playerName: 'm00cat',
  });
  await page.evaluate((demos) => {
    // The first scan is the project's pieces; Add to Project's scan brings the demo itself.
    let scans = 0;
    window.__mockInvokeHandlers.scan_directory = () => {
      scans += 1;
      const some = {
        name: 'some.dem', path: 'E:\\new\\some.dem', file_key: 'k-some', map_name: 'dod_anzio', signon_maps: ['dod_anzio', 'dod_flash'],
        is_pov: true, recorder_id: 'PLAYER_1', recorder_name: 'm00cat', local_player_index: 1, tickrate: 100, streaks: [],
      };
      return { demos: scans === 1 ? demos : [some], unchanged: 0, copies: [], cancelled: false };
    };
    window.__mockInvokeHandlers.find_demos_by_player = () => ({
      matches: [
        { path: 'E:\\new\\all.dem', copies: [], key: 'k-all', kind: 'recorded', demoType: 'POV', map: 'dod_anzio', maps: ['dod_anzio', 'dod_flash'], lengthSecs: 900, recorderName: 'm00cat', hltvName: null, playerName: 'm00cat' },
        { path: 'E:\\new\\some.dem', copies: [], key: 'k-some', kind: 'recorded', demoType: 'POV', map: 'dod_anzio', maps: ['dod_anzio', 'dod_flash'], lengthSecs: 900, recorderName: 'm00cat', hltvName: null, playerName: 'm00cat' },
        { path: 'E:\\new\\none.dem', copies: [], key: 'k-none', kind: 'recorded', demoType: 'POV', map: 'dod_anzio', maps: ['dod_anzio', 'dod_flash'], lengthSecs: 900, recorderName: 'm00cat', hltvName: null, playerName: 'm00cat' },
      ],
      demosFound: 3, copiesSkipped: 0, fromCache: 0, readNow: 3, inCloud: 0, unreadable: 0, unreadableExamples: [], cancelled: false, elapsedMs: 10,
    });
  }, [piece('all_split1_anzio', 'dod_anzio'), piece('all_split2_flash', 'dod_flash'), piece('some_split2_flash', 'dod_flash')]);
  await page.evaluate(() => document.querySelector('#add-folder-btn').click());
  await expect(page.locator('#master-demo-table-body')).toContainText('all_split1_anzio');

  await page.locator('#find-by-player-btn').click();
  await page.locator('#find-by-player-query').fill('m00cat');
  await page.locator('#find-by-player-search-btn').click();

  const row = (name) => page.locator('#find-by-player-body tr', { hasText: name });
  await expect(row('all.dem').locator('td').nth(6)).toHaveText('Split pieces in project');
  await expect(row('all.dem').locator('input')).toBeDisabled();
  await expect(row('some.dem').locator('td').nth(6)).toHaveText('Split pieces in project (1 of 2 maps)');
  await expect(row('some.dem').locator('input')).toBeEnabled();
  await expect(row('some.dem').locator('input')).not.toBeChecked();
  await expect(row('none.dem').locator('input')).toBeChecked();
  await expect(page.locator('#find-by-player-add-btn')).toHaveText('Add 1 demo to Project');
  // Select all not in project leaves the partly held one for the player to tick.
  await expect(page.locator('#find-by-player-select-new-btn')).toHaveAttribute('title', /only some of their Split Maps pieces/);
  await page.locator('#find-by-player-select-new-btn').click();
  await expect(row('some.dem').locator('input')).not.toBeChecked();
  await row('some.dem').locator('input').check();
  await expect(page.locator('#find-by-player-add-btn')).toHaveText('Add 2 demos to Project');
  // Add the partly held demo with the one that has none: the whole of it goes into the queue beside its piece.
  await page.locator('#find-by-player-add-btn').click();
  await expect(page.locator('#master-demo-table-body')).toContainText('some_split2_flash');
  await expect.poll(async () => (await calls(page, 'scan_directory')).length).toBe(2);
  const [, add] = await calls(page, 'scan_directory');
  expect(JSON.stringify(add.args)).toContain('some.dem');
  expect(JSON.stringify(add.args)).toContain('none.dem');
  expect(JSON.stringify(add.args)).not.toContain('all.dem');
  // The queue lists the whole demo beside its piece, and says nothing was left out.
  await expect(page.locator('#master-demo-table-body')).toContainText('some.dem');
  await expect(page.locator('#toast-container')).not.toContainText(/wasn't added|weren't added/);
});

test('trims and cuts of one recording are one row with their other lengths; one held only at another length stays tickable (#2075)', async ({ page }) => {
  await page.evaluate(() => {
    let scans = 0;
    window.__mockInvokeHandlers.scan_directory = () => {
      scans += 1;
      const trim = {
        name: 'armory_5s.dem', path: 'D:\\project\\armory_5s.dem', file_key: '2-aaa', map_name: 'dod_armory_b6', signon_maps: ['dod_armory_b6'],
        is_pov: false, recorder_id: null, recorder_name: null, local_player_index: 0, tickrate: 100, streaks: [],
      };
      return { demos: scans === 1 ? [trim] : [], unchanged: 0, copies: [], cancelled: false };
    };
    const hltv = (path, key, lengthSecs, otherLengths) => ({
      path, copies: [], key, kind: 'inHltv', demoType: 'HLTV', map: 'dod_armory_b6', maps: ['dod_armory_b6'],
      lengthSecs, recorderName: null, hltvName: 'Philly LAN Server 1 - HLTV', playerName: 'dicE m00cat', otherLengths,
    });
    window.__mockInvokeHandlers.find_demos_by_player = () => ({
      matches: [
        hltv('E:\\hltv\\armory_whole.dem', '900-aaa', 2629.1, [
          { path: 'E:\\hltv\\armory_half.dem', copies: [], key: '300-aaa', lengthSecs: 1340 },
          { path: 'E:\\hltv\\armory_5s.dem', copies: [], key: '2-aaa', lengthSecs: 5 },
        ]),
        hltv('E:\\hltv\\other_match.dem', '800-bbb', 1421, [
          { path: 'E:\\hltv\\other_match_cut.dem', copies: [], key: '700-bbb', lengthSecs: null },
        ]),
      ],
      demosFound: 5, copiesSkipped: 0, fromCache: 0, readNow: 5, inCloud: 0, unreadable: 0, unreadableExamples: [], cancelled: false, elapsedMs: 10,
    });
  });
  await page.evaluate(() => document.querySelector('#add-folder-btn').click());
  await expect(page.locator('#master-demo-table-body')).toContainText('armory_5s');

  await page.locator('#find-by-player-btn').click();
  await page.locator('#find-by-player-query').fill('m00cat');
  await page.locator('#find-by-player-search-btn').click();

  const rows = page.locator('#find-by-player-body tr');
  await expect(rows).toHaveCount(2);
  const row = (name) => page.locator('#find-by-player-body tr', { hasText: name });
  const file = row('armory_whole.dem').locator('td').nth(5);
  await expect(file).toHaveText('armory_whole.dem (+2 other lengths)');
  await expect(file).toHaveAttribute('title', /Same recording at other lengths:\n22:20 +E:\\hltv\\armory_half\.dem\n0:05 +E:\\hltv\\armory_5s\.dem/);
  await expect(row('armory_whole.dem').locator('td').nth(6)).toHaveText('Other length in project');
  await expect(row('armory_whole.dem').locator('input')).toBeEnabled();
  await expect(row('armory_whole.dem').locator('input')).not.toBeChecked();
  await expect(row('other_match.dem').locator('td').nth(5)).toHaveText('other_match.dem (+1 other length)');
  await expect(row('other_match.dem').locator('td').nth(5)).toHaveAttribute('title', /\? +E:\\hltv\\other_match_cut\.dem/);
  await expect(row('other_match.dem').locator('input')).toBeChecked();
  await expect(page.locator('#find-by-player-status')).toContainText('3 other lengths of a listed recording shown in its row');
  // Select all not in project leaves the one held at another length for the player.
  await page.locator('#find-by-player-select-new-btn').click();
  await expect(row('armory_whole.dem').locator('input')).not.toBeChecked();
  await expect(page.locator('#find-by-player-add-btn')).toHaveText('Add 1 demo to Project');
});

test('rows of one match are labelled with one number and one band, with a legend (#2119)', async ({ page }) => {
  await page.evaluate(() => {
    const demo = (path, key, demoType, sameMatch) => ({
      path, copies: [], key, kind: demoType === 'HLTV' ? 'inHltv' : 'recorded', demoType, map: 'dod_armory_b6', maps: ['dod_armory_b6'],
      lengthSecs: 1300, recorderName: demoType === 'HLTV' ? null : 'm00cat', hltvName: null, playerName: 'm00cat', otherLengths: [], sameMatch,
    });
    window.__mockInvokeHandlers.find_demos_by_player = () => ({
      // As the backend sends them: each match's rows together, first half first.
      matches: [
        demo('E:\\s8\\w4_h1.dem', '1-a', 'POV', 1),
        demo('E:\\s8\\w4_h2.dem', '2-a', 'POV', 1),
        demo('E:\\lan\\wsod25_hltv_h1.dem', '3-a', 'HLTV', 2),
        demo('E:\\lan\\wsod25_m00cat_h1.dem', '4-a', 'POV', 2),
        demo('E:\\other\\pub.dem', '5-a', 'POV', null),
      ],
      demosFound: 5, copiesSkipped: 0, fromCache: 0, readNow: 5, inCloud: 0, unreadable: 0, unreadableExamples: [], cancelled: false, elapsedMs: 10,
    });
  });
  await page.locator('#find-by-player-btn').click();
  const legend = page.locator('#find-by-player-match-legend');
  await expect(legend).toBeHidden();
  await page.locator('#find-by-player-query').fill('m00cat');
  await page.locator('#find-by-player-search-btn').click();

  const rows = page.locator('#find-by-player-body tr');
  await expect(rows).toHaveCount(5);
  await expect(page.locator('#find-by-player-table th').nth(7)).toHaveText('Same match');
  const cells = await rows.evaluateAll((trs) => trs.map((tr) => [tr.cells[5].textContent, tr.cells[7].textContent, tr.className.match(/find-by-player-match-\w+/)?.[0] || '']));
  expect(cells).toEqual([
    ['w4_h1.dem', 'Match 1', 'find-by-player-match-odd'],
    ['w4_h2.dem', 'Match 1', 'find-by-player-match-odd'],
    ['wsod25_hltv_h1.dem', 'Match 2', 'find-by-player-match-even'],
    ['wsod25_m00cat_h1.dem', 'Match 2', 'find-by-player-match-even'],
    ['pub.dem', '', ''],
  ]);
  await expect(rows.nth(0).locator('td').nth(7)).toHaveAttribute('title', /same map, server and players/);
  // The band shows on the row's first cell, the odd matches' in the light
  // blue token (over 3:1 against the window), the even ones' in another.
  const bandOf = (i) => rows.nth(i).locator('td').first().evaluate((td) => getComputedStyle(td).boxShadow);
  const infoLight = await page.evaluate(() => {
    const probe = document.createElement('div');
    probe.style.color = 'var(--info-light)';
    document.body.appendChild(probe);
    const color = getComputedStyle(probe).color;
    probe.remove();
    return color;
  });
  expect(await bandOf(0)).toContain('inset');
  expect(await bandOf(0)).toContain(infoLight);
  expect(await bandOf(2)).toContain('inset');
  expect(await bandOf(2)).not.toContain(infoLight);
  await expect(rows.nth(0).locator('td').first()).toHaveAttribute('title', /Light blue and grey only alternate/);
  await expect(rows.nth(4).locator('td').first()).not.toHaveAttribute('title', /.+/);
  await expect(legend).toBeVisible();
  await expect(legend).toContainText('The coloured bar on the left of those rows only tells two matches next to each other apart: light blue and grey take turns. The colour means nothing else.');
  // The legend sits above the table, in view before the rows.
  const above = await page.evaluate(() => document.querySelector('#find-by-player-match-legend').compareDocumentPosition(document.querySelector('#find-by-player-table')) & Node.DOCUMENT_POSITION_FOLLOWING);
  expect(above).toBeTruthy();
  await expect(legend).toContainText('A rematch gets its own number unless it was played straight after on the same server.');
  await expect(page.locator('#find-by-player-status')).toContainText('2 matches with more than one recording listed together');
});
