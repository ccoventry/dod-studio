// The new look's Demos list (demos_page.js): a card per demo, the filters that go
// on together, ticks a search hides, and everything today's queue could do still in
// reach. The switch itself and the pages around it are new-look.spec.js's.
import { test, expect } from './fixtures.js';
import { pressMenuButton } from './menu_press.js';
import { NAMES, bootList, makeHalf, makeList } from './new-demos-list-data.js';

const pane = (page) => page.locator('#master-pane');
const cards = (page) => page.locator('#master-demo-table-body .demo-card');
const card = (page, name) => cards(page).filter({ hasText: name });
const filtersButton = (page) => pane(page).locator('.demos-filters-btn');
const filterTick = (page, name) => pane(page).getByRole('group', { name: 'Filters', exact: true }).getByRole('checkbox', { name, exact: true });
const filtersOn = (page) => pane(page).getByRole('group', { name: 'Filters on' }).getByRole('button');
const tickWords = (page) => pane(page).locator('.demos-tick-words');
const review = (page) => page.locator('#review-highlights-btn');
const menuItem = (page, name) => page.locator('.context-menu-item').filter({ hasText: name });

/** A card's ⋯, once the list is still: a menu closes when the page scrolls,
 *  and the scroll that brings the button into view is told a frame later. */
async function cardMenu(page, name) {
  const more = (name ? card(page, name) : cards(page).first()).locator('.demo-card-menu');
  await more.scrollIntoViewIfNeeded();
  await page.evaluate(() => new Promise((resolve) => { requestAnimationFrame(() => requestAnimationFrame(resolve)); }));
  return more;
}

for (const [width, height] of [[1440, 900], [1000, 700], [800, 600]]) {
  test(`a card shows its demo whole and nothing is cut, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootList(page);
    await expect(cards(page).locator('.demo-card-file')).toHaveText(makeList().map((d) => d.name));
    const first = card(page, NAMES.AVALANCHE);
    // The name and the length on top, then who recorded it, the map, its highlights and their marks.
    await expect(first.locator('.demo-card-top')).toHaveText(`${NAMES.AVALANCHE}24:30⋯`);
    await expect(cards(page).locator('.demo-card-who')).toHaveText([
      'm00cat · dod_avalanche · 5 highlights2 / 2 / 0 / 1', 'Brain · dod_donner · 3 highlights3 / 0 / 0 / 0', 'HLTV demo · dod_kalt · 2 highlights1 / 1 / 0 / 0',
      'm00cat · dod_lennon2 · 2 highlights2 / 0 / 0 / 0', 'm00cat · dod_anzio · 1 highlight0 / 0 / 0 / 1', 'm00cat · dod_flash · 1 highlight1 / 0 / 0 / 0',
    ]);
    // What was left off the card is in a tooltip: where its clips are, and why Clear keeps it.
    await expect(first.locator('.demo-card-highlights')).toHaveAttribute('title', /^On the Clips page: 1 Captured, 1 Rendered\.\nThis demo has a Pending\/Captured\/Rendered status/);
    await expect(card(page, NAMES.HLTV).locator('.demo-card-length')).toHaveText('1:15:00');
    await expect(first.getByRole('img', { name: /^5 highlights\. On the Clips page: 1 Captured/ })).toBeVisible();
    await expect(card(page, NAMES.LONG).locator('.demo-card-warning')).toHaveText('Map crashed before');
    await expect(card(page, NAMES.LONG).locator('.demo-card-highlights')).toHaveAttribute('title', '1 ticked for capture.');
    await expect(cards(page).locator('.queue-tracked-badge')).toHaveCount(0);
    // Both panels open and a filter on: the most the side holds.
    await filtersButton(page).click();
    await filterTick(page, 'With kills').check();
    await page.getByRole('button', { name: 'Review options' }).click();
    await page.locator('#review-hltv-select').selectOption({ label: 'Players I pick' });
    await expect(page.locator('#review-hltv-add-team')).toBeVisible();
    const outside = await pane(page).evaluate((side) => {
      const edge = side.getBoundingClientRect();
      return [...side.querySelectorAll('*')].filter((node) => {
        const box = node.getBoundingClientRect();
        return box.width && (box.right > edge.right + 0.5 || box.left < edge.left - 0.5);
      }).map((node) => node.outerHTML.slice(0, 80));
    });
    expect(outside).toEqual([]);
    const cut = await pane(page).locator('.demo-card *, .demos-page button, .demos-tick-bar *')
      .evaluateAll((nodes) => nodes.filter((n) => n.clientWidth && n.scrollWidth > n.clientWidth).map((n) => n.textContent));
    expect(cut).toEqual([]);
  });
}

test('a name with nowhere to wrap, a long player name and no map stay whole on a card', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  const [demo] = makeList();
  const name = `${'longname'.repeat(10)}.dem`;
  const player = 'xXx<b>AVeryLongPlayerNameIndeed</b>'.repeat(3);
  await bootList(page, { demos: [{ ...demo, name, path: `D:/demos/${name}`, recorder_name: player, map_name: '' }] });
  await expect(cards(page).locator('.demo-card-file')).toHaveText(name);
  await expect(cards(page).locator('.demo-card-who')).toContainText(`${player} · Map not known · 5 highlights`);
  const fits = await cards(page).locator('.demo-card-file, .demo-card-who, .demo-card-top, .queue-name-cell')
    .evaluateAll((nodes) => nodes.every((n) => n.scrollWidth <= n.clientWidth));
  expect(fits).toBe(true);
});

test('a card keeps its row\'s warnings and buttons, and opens its demo', async ({ page }) => {
  await bootList(page);
  await expect(card(page, NAMES.MISSING).getByRole('button', { name: 'Locate…' })).toBeVisible();
  await expect(card(page, NAMES.TWO_MAPS).locator('.multimap-split-btn:not(.multimap-add-pieces-btn)')).toBeVisible();
  await expect(card(page, NAMES.TWO_MAPS).locator('.damaged-repair-btn').first()).toBeVisible();
  await card(page, NAMES.LONG).locator('.demo-card-file').click();
  await expect(card(page, NAMES.LONG)).toHaveClass(/table-row-selected/);
  await expect(page.locator('#detail-pane')).toContainText(NAMES.LONG);
});

test('the line over the cards says what each number is, with the totals of the demos shown', async ({ page }) => {
  await bootList(page);
  const key = pane(page).locator('.demos-tick-bar');
  await expect(key).toHaveText('6 demos · 14 highlights– 9 / K 3 / M 0 / S 2');
  // In words for a screen reader, and for a pointer.
  await expect(key.getByRole('img', { name: 'Review, all the demos shown: 9 not reviewed, 3 Keep, 0 Maybe, 2 Skip', exact: true })).toBeVisible();
  await expect(card(page, NAMES.HLTV).getByRole('img', { name: 'Review: 1 not reviewed, 1 Keep, 0 Maybe, 0 Skip', exact: true }))
    .toHaveAttribute('title', 'Review: 1 not reviewed, 1 Keep, 0 Maybe, 0 Skip');
  // The marks end where the cards' do.
  const right = (node) => node.locator('[role="img"][aria-label^="Review"]').evaluate((n) => n.getBoundingClientRect().right);
  expect(Math.abs(await right(key) - await right(card(page, NAMES.AVALANCHE)))).toBeLessThan(2);
  await page.locator('#demo-search-input').fill('kalt');
  await expect(key).toHaveText('1 of 6 demos · 2 highlights– 1 / K 1 / M 0 / S 0');
  await page.locator('#demo-search-input').fill('nothing by this name');
  await expect(key).toHaveText('0 of 6 demos · 0 highlights');
});

test('another copy of a recording is counted once, as in today\'s columns', async ({ page }) => {
  const [demo] = makeList();
  // Kill times on the demo's own clock, which is how two files are known as one recording.
  const streaks = demo.streaks.map((s) => ({ ...s, kills: s.kills.map(([tick, , weapon]) => [tick, tick / 100, weapon]), viewdemo_times: s.kills.map(([tick]) => tick / 100) }));
  const bare = streaks.map((s) => ({ ...s, curation: undefined, status: undefined }));
  await bootList(page, { demos: [{ ...demo, streaks }, { ...demo, name: 'zz_copy.dem', path: 'D:/other/zz_copy.dem', file_key: 'copy', streaks: bare }] });
  await expect(card(page, NAMES.AVALANCHE).locator('.demo-card-who')).toContainText('2 / 2 / 0 / 1');
  await expect(card(page, 'zz_copy.dem').locator('.demo-card-who')).toContainText('5 highlights0 / 0 / 0 / 0');
  await expect(pane(page).locator('.demos-tick-marks')).toHaveText('– 2 / K 2 / M 0 / S 1');
});

test('the filters go on together, each comes off by its own word or its tick, and Done closes the panel', async ({ page }) => {
  await bootList(page);
  await filtersButton(page).click();
  await filterTick(page, 'Multi-kill').check();
  await expect(cards(page)).toHaveCount(5);
  await filterTick(page, 'Headshot').check();
  await expect(cards(page)).toHaveCount(1);
  await expect(filtersButton(page)).toHaveText('Filters · 2');
  await expect(tickWords(page)).toHaveText('1 of 6 demos · 5 highlights');
  // Plain words, no pill around them.
  await expect(filtersOn(page).first()).toHaveCSS('border-top-width', '0px');
  await filtersOn(page).first().hover();
  await expect(filtersOn(page).first()).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
  await filtersOn(page).filter({ hasText: 'Headshot' }).click();
  await expect(cards(page)).toHaveCount(5);
  await expect(filterTick(page, 'Headshot')).not.toBeChecked();
  await expect(filterTick(page, 'Multi-kill')).toBeChecked();
  await filterTick(page, 'Headshot').check();
  await expect(cards(page)).toHaveCount(1);
  await filterTick(page, 'Headshot').uncheck();
  await expect(cards(page)).toHaveCount(5);
  await expect(filterTick(page, 'Headshot')).toBeFocused();
  await page.locator('#master-player-filter').selectOption('2');
  await expect(filtersOn(page)).toHaveText(['Multi-kill×', 'Recorded by Brain×']);
  await expect(cards(page)).toHaveCount(1);
  await pane(page).getByRole('button', { name: 'Clear all' }).click();
  await expect(cards(page)).toHaveCount(6);
  await expect(filtersButton(page)).toHaveText('Filters');
  await filterTick(page, 'Has my work').check();
  await expect(cards(page).locator('.demo-card-highlights[title*="This demo has"]')).toHaveCount(await cards(page).count());
  await pane(page).getByRole('button', { name: 'Done' }).click();
  await expect(filterTick(page, 'Has my work')).toBeHidden();
  // Still on, and still seen to be.
  await expect(filtersOn(page)).toHaveCount(1);
});

test('a filter that can\'t be picked looks it, and says why', async ({ page }) => {
  const bare = (s) => ({ ...s, curation: undefined, status: undefined, notes: undefined, clipName: undefined, start_index: undefined, end_index: undefined });
  await bootList(page, { demos: makeList().slice(0, 1).map((d) => ({ ...d, streaks: d.streaks.map(bare) })) });
  await filtersButton(page).click();
  const mine = filterTick(page, 'Has my work');
  await expect(mine).toBeDisabled();
  await expect(mine).toHaveCSS('cursor', 'not-allowed');
  await expect(mine).toHaveCSS('opacity', '0.5');
  await expect(mine).toHaveAttribute('title', /./);
  await expect(filterTick(page, 'Headshot')).toHaveCSS('opacity', '1');
});

test('ticks outlast a search, and say how many it hides', async ({ page }) => {
  await bootList(page);
  await expect(tickWords(page)).toHaveText('6 demos · 14 highlights');
  const search = page.locator('#demo-search-input');
  await search.fill('avalanche');
  const [box, cross] = [await search.boundingBox(), await pane(page).locator('.clearable-x').boundingBox()];
  expect(Math.abs((cross.y + cross.height / 2) - (box.y + box.height / 2))).toBeLessThan(3);
  await cards(page).getByRole('checkbox').check();
  await search.fill('kalt');
  await cards(page).getByRole('checkbox').check();
  await expect(tickWords(page)).toHaveText('2 of 6 ticked, 1 hidden');
  await search.fill('');
  await expect(tickWords(page)).toHaveText('2 of 6 ticked');
  await page.locator('#master-select-all-cb').check();
  await expect(tickWords(page)).toHaveText('6 of 6 ticked');
});

test('Review counts again as an HLTV player is picked and taken off', async ({ page }) => {
  const demos = makeList().filter((d) => d.is_pov === false);
  demos[0].streaks.forEach((s, i) => Object.assign(s, { target_player: ['stealth', 'Brain'][i], steam_id: `7656119000000000${i}` }));
  await bootList(page, { demos });
  await page.getByRole('button', { name: 'Review options' }).click();
  await page.locator('#review-hltv-select').selectOption('picked');
  await expect(review(page)).toHaveText('Review 0 highlights in the game');
  await page.locator('#review-hltv-add-player').selectOption({ label: 'stealth' });
  await expect(review(page)).toHaveText('Review 1 highlight in the game');
  await page.locator('.review-hltv-chip-x').click();
  await expect(review(page)).toHaveText('Review 0 highlights in the game');
});

test('a project\'s HLTV player shows in the box as the count goes by them', async ({ page }) => {
  await bootList(page, { demos: [] });
  const open = (project, demos, hltv) => page.evaluate(([path, json]) => {
    Object.assign(window.__mockInvokeHandlers, {
      'plugin:dialog|open': () => path, load_project_session: () => json, files_exist: ({ paths }) => paths.map(() => true),
    });
    document.querySelector('#load-project-btn').click();
  }, [`D:/p/${project}.dodstudio`, JSON.stringify({ version: '1', demos, takeIndex: {}, review: { hltv, hltv_players: [] } })]);
  const box = page.locator('#review-hltv-select');
  await open('monday', makeList().filter((d) => d.recorder_id !== '2'), '1');
  await expect(cards(page)).toHaveCount(5);
  await expect(box).toHaveValue('1');
  // The offer to scan the project's demos again.
  await page.locator('#themed-confirm-cancel-btn').click();
  // One opened while the box is in use, on a player it doesn't list yet.
  await page.getByRole('button', { name: 'Review options' }).click();
  await box.focus();
  await open('tuesday', makeList(), '2');
  await expect(cards(page)).toHaveCount(6);
  await page.locator('#demo-search-input').focus();
  await expect(box).toHaveValue('2');
});

test('Review says how many highlights it plays, as its toast then does', async ({ page }) => {
  // Without the missing demo, which a review asks about first.
  await bootList(page, { demos: makeList().filter((d) => !d.missing) });
  await page.evaluate(() => Object.assign(window.__mockInvokeHandlers, {
    files_exist: ({ paths }) => paths.map(() => true),
    check_running_game: () => ({ state: 'match', pid: 1 }),
    check_engine_processes: () => true,
    start_highlight_review: ({ highlights }) => ({ count: highlights.length, launched: false, pid: 1 }),
  }));
  const toast = page.locator('.toast').last();
  const same = async (label) => {
    await expect(review(page)).toHaveText(`Review ${label} in the game`);
    await review(page).click();
    await expect(toast).toContainText(`Reviewing ${label} in Day of Defeat.`);
    await expect(review(page)).toBeEnabled();
  };
  const covers = page.locator('#review-covers-select');
  // Nobody in the HLTV demo recorded one of the others.
  await same('10 highlights');
  await page.getByRole('button', { name: 'Review options' }).click();
  await page.locator('#review-hltv-select').selectOption({ label: 'Everyone' });
  await same('12 highlights');
  await covers.selectOption('keep');
  await same('3 highlights');
  await page.locator('#demo-search-input').fill('kalt');
  await same('1 highlight');
  await page.locator('#demo-search-input').fill('');
  await card(page, NAMES.AVALANCHE).getByRole('checkbox').check();
  await same('2 highlights');
  // A mark changed on the right, and one no highlight has.
  await card(page, NAMES.AVALANCHE).locator('.demo-card-file').click();
  await page.locator('#detail-pane .highlights-item').nth(3).getByRole('button', { name: 'Keep' }).click();
  await same('3 highlights');
  await covers.selectOption('maybe');
  await expect(review(page)).toHaveText('Review 0 highlights in the game');
  // Grey, and a press still says why.
  await expect(review(page)).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
  await review(page).click();
  await expect(toast).not.toContainText('Reviewing');
  await covers.selectOption('keep');
  await page.mouse.move(0, 0);
  await expect(review(page)).toHaveCSS('background-color', 'rgb(46, 125, 91)');
});

test('the review\'s options sit beside it, HLTV\'s only with an HLTV demo in the list', async ({ page }) => {
  await bootList(page);
  await page.getByRole('button', { name: 'Review options' }).click();
  await expect(page.locator('#review-hltv-select')).toBeVisible();
  await expect(page.locator('#review-fast-forward-cb')).toBeVisible();
  await page.locator('#review-covers-select').selectOption('unmarked');
  await expect(pane(page).locator('.demos-review-plays')).toHaveText('Review plays: Unmarked');
  await pressMenuButton(await cardMenu(page, NAMES.HLTV));
  await menuItem(page, 'Remove from Queue').click();
  await page.locator('#clear-all-confirm-btn').click();
  await expect(cards(page)).toHaveCount(5);
  await expect(page.locator('#review-hltv-select')).toBeHidden();
  await expect(page.locator('#review-covers-select')).toBeVisible();
});

test('a card names its player once a late look-up finds them', async ({ page }) => {
  const [demo] = makeList();
  delete demo.recorder_id;
  delete demo.recorder_name;
  await bootList(page, { demos: [demo] });
  const who = cards(page).locator('.demo-card-who');
  await expect(who).toContainText('No recording player found · dod_avalanche');
  await page.evaluate((path) => window.__mockEmit('demo_players', {
    lane: 'queue', path, players: [{ id: '7', name: 'stealth', recorder: true }],
  }), demo.path);
  await expect(who).toContainText('stealth · dod_avalanche');
});

test('the list sorts by map and by player, and today\'s look goes back to Order added', async ({ page }) => {
  await bootList(page);
  const sort = page.locator('#master-sort-by-select');
  await sort.selectOption({ label: 'Map' });
  await expect(cards(page).locator('.demo-card-map').first()).toHaveText('dod_anzio');
  await sort.selectOption({ label: 'Player' });
  await expect(cards(page).locator('.demo-card-file').first()).toHaveText(NAMES.LONG);
  // No recorder to sort by.
  await expect(cards(page).locator('.demo-card-file').last()).toHaveText(NAMES.HLTV);
  await page.locator('#master-group-by-select').selectOption({ label: 'Map' });
  await expect(page.locator('#master-demo-table-body .queue-match-header')).toHaveCount(6);
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await expect(sort).toHaveValue('added');
  await expect(sort.locator('option')).toHaveCount(5);
  await expect(page.locator('#master-demo-table thead')).toBeVisible();
  await expect(cards(page)).toHaveCount(0);
});

test('"+ Add demos" opens today\'s ways to add, and closes on Escape or a press outside', async ({ page }) => {
  await bootList(page);
  const add = pane(page).getByRole('button', { name: '+ Add demos' });
  await add.click();
  for (const id of ['#add-files-btn', '#add-folder-btn', '#find-by-player-btn', '#scan-include-subfolders']) {
    await expect(page.locator(id)).toBeInViewport({ ratio: 1 });
  }
  await page.keyboard.press('Escape');
  await expect(page.locator('#add-files-btn')).toBeHidden();
  await expect(add).toBeFocused();
  await add.click();
  await pane(page).locator('.demos-title').click();
  await expect(page.locator('#add-files-btn')).toBeHidden();
  // Tab past its last box closes it, and a button in it hands the focus back.
  await add.click();
  await page.locator('#scan-include-subfolders').press('Tab');
  await expect(page.locator('#add-files-btn')).toBeHidden();
  await add.click();
  await page.locator('#add-folder-btn').press('Enter');
  await expect(add).toBeFocused();
});

test('the list\'s menu clears the demos with no work, and says what to tick first', async ({ page }) => {
  await bootList(page);
  await page.getByRole('button', { name: 'More for the list' }).click();
  await expect(menuItem(page, 'Clear ticked demos')).toHaveAttribute('aria-disabled', 'true');
  await menuItem(page, 'Clear demos with no work').click();
  await expect(card(page, NAMES.SINGLES)).toHaveCount(0);
  await expect(card(page, NAMES.TWO_MAPS)).toHaveCount(1);
});

test('Esc closes each panel and goes back to its button', async ({ page }) => {
  await bootList(page);
  for (const [name, inside] of [['Filters', '#master-player-filter'], ['Review options', '#review-covers-select']]) {
    const toggle = pane(page).getByRole('button', { name, exact: true });
    await toggle.click();
    await page.locator(inside).focus();
    await page.keyboard.press('Escape');
    await expect(page.locator(inside)).toBeHidden();
    await expect(toggle).toBeFocused();
  }
});

test('the menus work by key, and leave the open demo open', async ({ page }) => {
  await bootList(page);
  await card(page, NAMES.LONG).locator('.demo-card-file').click();
  await (await cardMenu(page, NAMES.LONG)).press('Enter');
  await expect(menuItem(page, 'Launch Preview')).toBeFocused();
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'More for the list' }).press('Enter');
  await expect(menuItem(page, 'Teams')).toBeFocused();
  await page.keyboard.press('End');
  await expect(menuItem(page, 'Clear all demos')).toBeFocused();
  await expect(card(page, NAMES.LONG)).toHaveClass(/table-row-selected/);
  await page.keyboard.press('Escape');
  // On its first choice, so the key changes nothing there either.
  await page.locator('#master-group-by-select').press('ArrowUp');
  await expect(card(page, NAMES.LONG)).toHaveClass(/table-row-selected/);
});

test('a capture batch holds the list\'s menu, as it does today\'s buttons', async ({ page }) => {
  await bootList(page);
  await page.evaluate(() => window.__mockEmit('capture_status', { running: true }));
  await page.getByRole('button', { name: 'More for the list' }).click();
  await expect(page.locator('.context-menu-item[aria-disabled="true"]')).toHaveCount(3);
  await expect(menuItem(page, 'Clear all demos')).toHaveAttribute('title', /capture batch/i);
});

test('one player\'s demos can still be picked out of a list with an HLTV demo in it', async ({ page }) => {
  await bootList(page, { demos: makeList().filter((d) => d.recorder_name !== 'Brain') });
  await filtersButton(page).click();
  await page.locator('#master-player-filter').selectOption('1');
  await expect(cards(page)).toHaveCount(4);
  await expect(card(page, NAMES.HLTV)).toHaveCount(0);
});

test('an answer about crashed maps that comes after the look was off and on leaves it working', async ({ page }) => {
  await bootList(page);
  const answer = await page.evaluateHandle(() => {
    const waiting = [];
    window.__mockInvokeHandlers.crash_map_warnings = () => new Promise((resolve) => { waiting.push(resolve); });
    return waiting;
  });
  const flip = () => page.evaluate(() => document.querySelector('#config-new-ui').click());
  await flip();
  await flip();
  await expect.poll(() => answer.evaluate((w) => w.length)).toBeGreaterThan(0);
  await flip();
  await flip();
  await answer.evaluate((w) => w[0]([{ demo_name: 'x', map: 'dod_kalt', cause: 'Too many models.', build: 'x', count: 1, last_unix_secs: 1 }]));
  await cards(page).getByRole('checkbox').first().check();
  await expect(tickWords(page)).toHaveText('1 of 6 ticked');
});

test('a half in parts names its player when only its second part knows them', async ({ page }) => {
  const [first, second] = makeHalf();
  await bootList(page, { demos: [{ ...first, recorder_id: null, recorder_name: null }, second], half: true });
  await page.locator('#queue-attention-review-btn').click();
  await page.locator('#queue-attention-rows').getByRole('button', { name: 'Group', exact: true }).click();
  await page.keyboard.press('Escape');
  await expect(cards(page)).toHaveCount(1);
  await expect(cards(page).locator('.demo-card-who')).toContainText('m00cat · dod_flash');
});

test('a half\'s menu has what a demo\'s has, for all its parts', async ({ page }) => {
  await bootList(page, { demos: makeHalf(), half: true });
  await page.locator('#queue-attention-review-btn').click();
  await page.locator('#queue-attention-rows').getByRole('button', { name: 'Group', exact: true }).click();
  await page.keyboard.press('Escape');
  await expect(cards(page)).toHaveCount(1);
  await pressMenuButton(await cardMenu(page));
  await expect(page.locator('.context-menu-item')).toHaveText([
    'Review this half', 'Open Folder in Explorer', 'Copy Demo Name', 'Ungroup this half', /^Remove all parts from /,
  ]);
});

test('a half in parts is one card, its length and counts added up, that opens and ungroups', async ({ page }) => {
  await bootList(page, { demos: makeHalf(), half: true });
  await page.locator('#queue-attention-review-btn').click();
  await page.locator('#queue-attention-rows').getByRole('button', { name: 'Group', exact: true }).click();
  await page.keyboard.press('Escape');
  await expect(cards(page)).toHaveCount(1);
  const group = cards(page).first();
  await expect(group.locator('.demo-card-file')).toContainText('half_part_1.dem + 1 more');
  await expect(group.locator('.demo-card-length')).toHaveText('20:00');
  await expect(group.locator('.demo-card-highlights')).toHaveText('3 highlights');
  await group.getByRole('checkbox').check();
  await expect(tickWords(page)).toHaveText('2 of 2 ticked');
  await group.locator('.demo-group-toggle').click();
  await expect(cards(page)).toHaveCount(3);
  // A filter that shows one part shortens no recording.
  await page.locator('#demo-search-input').fill('part_2');
  await expect(cards(page).first().locator('.demo-card-length')).toHaveText('20:00');
  await page.locator('#demo-search-input').fill('');
  await pressMenuButton(await cardMenu(page));
  await menuItem(page, 'Ungroup').click();
  await expect(cards(page)).toHaveCount(2);
});

test('an empty list says how to fill it and has nothing else under the header', async ({ page }) => {
  await bootList(page, { demos: [] });
  await expect(review(page)).toHaveText('Review highlights');
  await expect(pane(page).locator('.demos-drop')).toBeVisible();
  await expect(pane(page).locator('.demos-drop')).toHaveText(/^No demos yet/);
  await expect(pane(page).locator('.demos-tick-bar')).toBeHidden();
  await expect(page.locator('#master-demo-table')).toBeHidden();
  await expect(pane(page).locator('.demos-scan')).toBeHidden();
  await page.evaluate(() => {
    window.__mockInvokeHandlers.scan_directory = () => new Promise(() => {});
    document.querySelector('#add-folder-btn').click();
  });
  await expect(pane(page).locator('.demos-drop')).toHaveText('Reading demos…');
});

test('the scan\'s line goes when it is closed, and comes back with the next scan', async ({ page }) => {
  await bootList(page);
  const line = pane(page).locator('.demos-scan');
  await expect(line).toContainText('6 demos');
  const said = await page.locator('#scan-status').textContent();
  await line.getByRole('button', { name: 'Hide this line' }).click();
  await expect(line).toBeHidden();
  await expect(page.locator('#demo-search-input')).toBeFocused();
  // A job that ends with no words of its own leaves it closed.
  const job = await page.evaluateHandle(async () => {
    const progress = (await import('/src/queue_progress.js')).queueProgress();
    let running;
    return { begin: () => { running = progress.begin(); }, end: (text) => progress.end(running, text) };
  });
  await job.evaluate((j) => j.begin());
  await expect(line).toBeVisible();
  await job.evaluate((j) => j.end());
  await expect(line).toBeHidden();
  // One that ends in the closed words says them again.
  await job.evaluate((j) => j.begin());
  await expect(line).toBeVisible();
  await job.evaluate((j, text) => j.end(text), said);
  await expect(line).toContainText(said);
  await line.getByRole('button', { name: 'Hide this line' }).click();
  await expect(line).toBeHidden();
  await page.evaluate(() => {
    window.__mockInvokeHandlers.scan_directory = () => new Promise(() => {});
    document.querySelector('#add-folder-btn').click();
  });
  await expect(line).toBeVisible();
});

test('a long group heading wraps and widens nothing', async ({ page }) => {
  await bootList(page);
  await page.locator('#master-group-by-select').selectOption({ label: 'Folder' });
  const label = page.locator('#master-demo-table .queue-match-header span').first();
  const wrapper = pane(page).locator('.table-wrapper');
  for (const folder of ['a long folder name/', 'a_long_folder_name_']) {
    await label.evaluate((el, text) => { el.textContent = text; }, `D:/demos/${folder.repeat(8)}`);
    expect(await wrapper.evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
    expect((await label.boundingBox()).height).toBeGreaterThan(30);
  }
});

test('the drop box is there while something is dragged over the list, and not before', async ({ page }) => {
  await bootList(page);
  await expect(pane(page).locator('.demos-drop')).toBeHidden();
  await pane(page).evaluate((el) => el.classList.add('drop-zone-hover'));
  await expect(pane(page).locator('.demos-drop')).toBeVisible();
  await expect(pane(page).locator('.demos-drop')).toBeInViewport();
});

test('a demo\'s ⋯ shows on the open one and the one pointed at or tabbed to', async ({ page }) => {
  await bootList(page);
  const more = (name) => card(page, name).locator('.demo-card-menu');
  await card(page, NAMES.AVALANCHE).locator('.demo-card-file').click();
  await page.mouse.move(0, 0);
  await expect(more(NAMES.AVALANCHE)).toHaveCSS('opacity', '1');
  await expect(more(NAMES.LONG)).toHaveCSS('opacity', '0');
  await card(page, NAMES.LONG).hover();
  await expect(more(NAMES.LONG)).toHaveCSS('opacity', '1');
  await page.mouse.move(0, 0);
  await more(NAMES.LONG).focus();
  await expect(more(NAMES.LONG)).toHaveCSS('opacity', '1');
});

test('Teams is in the list\'s menu', async ({ page }) => {
  await bootList(page);
  await page.getByRole('button', { name: 'More for the list' }).click();
  await menuItem(page, 'Teams').click();
  await expect(page.locator('#teams-modal')).toBeVisible();
});

test('a damaged demo is said in plain words, and Fix opens what mends it', async ({ page }) => {
  await bootList(page, { demos: makeList().filter((d) => d.name === NAMES.TWO_MAPS).map((d) => ({ ...d, signon_maps: [d.map_name] })) });
  await expect(page.locator('#queue-attention-text')).toHaveText('1 demo is damaged');
  await page.getByRole('button', { name: 'Fix…' }).click();
  await expect(page.locator('#queue-attention-modal')).toBeVisible();
});

test('that a project opened is said for a moment, and goes by itself', async ({ page }) => {
  await page.clock.install();
  await bootList(page, { demos: [] });
  await page.evaluate((json) => {
    Object.assign(window.__mockInvokeHandlers, { 'plugin:dialog|open': () => 'D:/p/a.dodstudio', load_project_session: () => json, files_exist: ({ paths }) => paths.map(() => true) });
    document.querySelector('#load-project-btn').click();
  }, JSON.stringify({ version: '1', demos: makeList().slice(0, 2), takeIndex: {} }));
  const line = pane(page).locator('.demos-scan');
  await expect(line).toContainText('Opened the project: 2 demos');
  await page.clock.runFor(8000);
  await expect(line).toBeHidden();
});
