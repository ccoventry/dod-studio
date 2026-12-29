// The new look's Demos list with what a real project brings and made-up demos don't:
// players with very long names and with many of them, tens of thousands of highlights,
// and windows with little room. The list itself is new-demos-list.spec.js's.
import { test, expect } from './fixtures.js';
import { NAMES, bootList, makeList } from './new-demos-list-data.js';

const pane = (page) => page.locator('#master-pane');
const side = (page) => page.locator('#pane-workspace');
const cards = (page) => page.locator('#master-demo-table-body .demo-card');
const box = (page, id) => page.locator(id);

const LONG_NAME = 'a player with one very long name '.repeat(9).trim();
const MANY_NAMES = Array.from({ length: 24 }, (_, i) => `an old name of theirs ${i + 1}`);

/** Demos recorded by one player under many names, and an HLTV one of players with long ones. */
function longList() {
  const [pov, , hltv] = makeList();
  const recorded = MANY_NAMES.map((recorder_name, i) => ({
    ...pov, name: `half_${i}.dem`, path: `D:/demos/half_${i}.dem`, file_key: `half${i}`, recorder_id: '76561198000000009', recorder_name,
  }));
  const streaks = [LONG_NAME, ...MANY_NAMES].map((target_player, i) => ({
    ...hltv.streaks[0], target_player, steam_id: i ? '76561198000000009' : '76561198000000011',
  }));
  return [...recorded, { ...hltv, streaks }];
}

/** How far the left side and its list scroll sideways. */
const sideways = (page) => side(page).evaluate((el) => [el, el.querySelector('.table-wrapper')].map((n) => n.scrollWidth - n.clientWidth));

async function inside(page, panel, selector) {
  const outer = await panel.boundingBox();
  for (const inner of await page.locator(selector).all()) {
    const { x, width } = await inner.boundingBox();
    expect(x).toBeGreaterThanOrEqual(outer.x);
    expect(x + width).toBeLessThanOrEqual(outer.x + outer.width);
  }
}

for (const [width, height] of [[1440, 900], [960, 640], [800, 600]]) {
  test(`players with long names and with many keep every box in its panel, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootList(page, { demos: longList() });
    await page.getByRole('button', { name: 'Review options' }).click();
    const panel = pane(page).getByRole('group', { name: 'Review options' });
    const hltv = box(page, '#review-hltv-select');
    await inside(page, panel, '#review-hltv-select');
    expect(await sideways(page)).toEqual([0, 0]);

    await hltv.selectOption('picked');
    for (const id of ['76561198000000011', '76561198000000009']) await box(page, '#review-hltv-add-player').selectOption(id);
    const picked = page.locator('.review-hltv-chip');
    await expect(picked).toHaveCount(2);
    await inside(page, panel, '#review-hltv-select, #review-hltv-add-player, #review-hltv-add-team, .review-hltv-chip, .review-hltv-chip-x');
    for (const chip of await picked.all()) expect((await chip.boundingBox()).height).toBeLessThan(30);
    await expect(picked.last().locator('span')).toHaveAttribute('title', /an old name of theirs 24/);
    expect(await sideways(page)).toEqual([0, 0]);
  });

  test(`Recorded by a player with many names is a chip of one line, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootList(page, { demos: longList() });
    await pane(page).locator('.demos-filters-btn').click();
    await box(page, '#master-player-filter').selectOption('76561198000000009');
    await inside(page, pane(page).getByRole('group', { name: 'Filters', exact: true }), '#master-player-filter');
    await pane(page).getByRole('button', { name: 'Done' }).click();
    const chip = pane(page).getByRole('group', { name: 'Filters on' }).getByRole('button');
    await expect(chip).toHaveAttribute('title', /^Recorded by an old name of theirs 1 .*theirs 24/);
    const [at, bar] = [await chip.boundingBox(), await pane(page).locator('.demos-tick-bar').boundingBox()];
    expect(at.height).toBeLessThan(30);
    expect(at.y + at.height).toBeLessThanOrEqual(bar.y);
    // Its words stay in it, and its cross in sight.
    expect(await chip.evaluate((el) => el.scrollHeight - el.clientHeight)).toBeLessThanOrEqual(0);
    const cross = await chip.locator('.demos-chip-x').boundingBox();
    expect(cross.x + cross.width).toBeLessThanOrEqual(at.x + at.width);
    expect(await sideways(page)).toEqual([0, 0]);
    await chip.click();
    await expect(chip).toHaveCount(0);
  });
}

test('a group of a player with many names has a short heading that still counts', async ({ page }) => {
  await bootList(page, { demos: longList() });
  await box(page, '#master-group-by-select').selectOption('player');
  const heading = page.locator('#master-demo-table .queue-match-header').first();
  await expect(heading.locator('.queue-heading-text')).toHaveText(/^an old name of theirs 1 \/ .*… · 24 demos, 120 highlights$/);
  await expect(heading.locator('td')).toHaveAttribute('title', /^an old name of theirs 1 \/ .*theirs 24 .*\(STEAM_/);
  await expect(heading.getByRole('checkbox')).toHaveAccessibleName(/^Tick every demo in an old name/);
});

/** Whether a dropdown's choice has the room its words need. */
const saysItWhole = (select) => select.evaluate((el) => {
  const style = getComputedStyle(el);
  const pen = document.createElement('canvas').getContext('2d');
  pen.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
  const room = el.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
  return pen.measureText(el.selectedOptions[0].textContent).width <= room + 0.5;
});

for (const width of [800, 960, 1152, 1440]) {
  test(`Group by and Sort by say their choice whole, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 700 });
    await bootList(page);
    const sort = box(page, '#master-sort-by-select');
    const group = box(page, '#master-group-by-select');
    expect(await saysItWhole(sort)).toBe(true);
    expect(await saysItWhole(group)).toBe(true);
    // With Filters beside them on one line, at the choices they start with and with one on.
    const filters = pane(page).locator('.demos-filters-btn');
    const apart = async () => {
      const middles = await Promise.all([sort, group, filters].map(async (n) => {
        const at = await n.boundingBox();
        return at.y + at.height / 2;
      }));
      return Math.max(...middles) - Math.min(...middles);
    };
    expect(await apart()).toBeLessThan(4);
    // The room Windows' scroll bar takes, which this browser hides.
    await side(page).evaluate((el) => { el.style.paddingRight = '15px'; });
    await filters.click();
    const panel = pane(page).getByRole('group', { name: 'Filters', exact: true });
    for (const chip of await panel.locator('.demos-chip').all()) if (await chip.isEnabled()) await chip.click();
    await panel.getByRole('button', { name: 'Done' }).click();
    await expect(filters).toHaveText(/[3-9]/);
    expect(await apart()).toBeLessThan(4);
    await sort.selectOption('highlights');
    await group.selectOption('type');
    expect(await saysItWhole(sort)).toBe(true);
    expect(await saysItWhole(group)).toBe(true);
    expect(await sideways(page)).toEqual([0, 0]);
  });
}

test('both sides fit a 960px window', async ({ page }) => {
  await page.setViewportSize({ width: 960, height: 640 });
  await bootList(page);
  expect(await page.locator('#main-content-split').evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
});

for (const [width, height, scroller] of [[1000, 700, 'pane-workspace'], [800, 600, 'pane-workspace'], [1440, 900, 'table-wrapper']]) {
  test(`one thing scrolls on the left, ${width} by ${height}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    const demos = longList();
    // Enough in the totals for a second line of them in the low windows.
    demos[1].streaks = Array.from({ length: 1204 }, () => ({ ...demos[1].streaks[0], status: 'Pending', selected: true }));
    await bootList(page, { demos });
    const scrolls = await side(page).evaluate((el) => [el, ...el.querySelectorAll('*')]
      .filter((n) => ['auto', 'scroll'].includes(getComputedStyle(n).overflowY) && n.scrollHeight > n.clientHeight)
      .map((n) => n.id || n.className));
    expect(scrolls).toEqual([scroller]);
    // The totals stay in sight, over the last card or under it.
    const foot = await pane(page).locator('.demos-foot').boundingBox();
    const area = await side(page).boundingBox();
    expect(Math.abs(foot.y + foot.height - (area.y + area.height))).toBeLessThan(2);
    if (scroller === 'pane-workspace') expect(foot.height).toBeGreaterThan(41);
    // A card brought into view, as the arrow keys do, stops above them.
    const card = cards(page).nth(12);
    await card.evaluate((el) => el.scrollIntoView({ block: 'nearest' }));
    const at = await card.boundingBox();
    expect(at.y + at.height).toBeLessThanOrEqual((await pane(page).locator('.demos-foot').boundingBox()).y + 1);
  });
}

for (const [width, height, look] of [[1440, 900, true], [1000, 700, true], [1440, 900, false]]) {
  test(`the list follows the arrow keys, ${width} by ${height}, the new look ${look ? 'on' : 'off'}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootList(page, { demos: longList() });
    if (!look) await page.evaluate(() => document.querySelector('#config-new-ui').click());
    const open = page.locator('#master-demo-table-body .table-row-selected');
    const step = async (key, name) => {
      for (let i = 0; i < 20; i++) await page.keyboard.press(key);
      await expect(open).toContainText(name);
      await expect(open).toBeInViewport({ ratio: 0.98 });
      if (!look) return;
      const at = await open.boundingBox();
      expect(at.y + at.height).toBeLessThanOrEqual((await pane(page).locator('.demos-foot').boundingBox()).y + 1);
    };
    await page.evaluate(() => document.activeElement?.blur());
    await page.locator('#master-demo-table-body tr').first().click();
    await step('ArrowDown', 'half_20.dem');
    await step('ArrowUp', 'half_0.dem');
  });
}

test('a short list in a low window still fills its side, which takes a drop', async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 740 });
  await bootList(page, { demos: makeList().slice(0, 1) });
  const bottom = async (locator) => {
    const at = await locator.boundingBox();
    return at.y + at.height;
  };
  const end = await bottom(side(page));
  expect(Math.abs(await bottom(pane(page)) - end)).toBeLessThan(2);
  expect(Math.abs(await bottom(pane(page).locator('.demos-foot')) - end)).toBeLessThan(2);
});

test('a picked player whose demo is gone keeps the tooltip that says so', async ({ page }) => {
  const hltv = makeList()[2];
  const watched = (name, target_player, steam_id) => ({
    ...hltv, name, path: `D:/demos/${name}`, file_key: name, streaks: [{ ...hltv.streaks[0], target_player, steam_id }],
  });
  const gone = watched('gone_soon.dem', 'Brain', '76561198000000011');
  await bootList(page, { demos: [gone, watched('stays.dem', 'm00cat', '76561198000000009')] });
  // While it is in view: a scroll back up to the menu's button would close the menu.
  await page.getByRole('checkbox', { name: `Tick ${gone.name}` }).check();
  await page.getByRole('button', { name: 'Review options' }).click();
  await box(page, '#review-hltv-select').selectOption('picked');
  await box(page, '#review-hltv-add-player').selectOption('76561198000000011');
  const chip = page.locator('.review-hltv-chip');
  const name = chip.locator('span');
  await expect(name).toHaveAttribute('title', /^Brain[^\n]*$/);
  await page.getByRole('button', { name: 'More for the list' }).click();
  await page.locator('.context-menu-item').filter({ hasText: 'Clear ticked demos' }).click();
  await page.locator('#clear-all-confirm-btn, #themed-confirm-ok-btn').filter({ visible: true }).click();
  await expect(cards(page)).toHaveCount(1);
  const why = /No highlights in the queue's HLTV demos/;
  await expect(name).toHaveAttribute('title', why);
  await expect(name).toHaveAttribute('title', /^Brain/);
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await expect(name).not.toHaveAttribute('title', /./);
  await expect(chip).toHaveAttribute('title', why);
});

test('Enter on Clear all keeps the focus in the panel', async ({ page }) => {
  await bootList(page);
  await pane(page).locator('.demos-filters-btn').click();
  const filters = pane(page).getByRole('group', { name: 'Filters', exact: true });
  await filters.getByRole('button', { name: 'Multi-kill' }).click();
  await filters.getByRole('button', { name: 'Clear all' }).press('Enter');
  await expect(filters.getByRole('button', { name: 'Clear all' })).toBeDisabled();
  await expect(filters.getByRole('button', { name: 'Done' })).toBeFocused();
});

test('Cancel Scan hands the focus to the search, pressed or gone with the scan', async ({ page }) => {
  await bootList(page);
  const cancel = pane(page).locator('#cancel-scan-btn');
  const search = page.locator('#demo-search-input');
  const scan = async () => {
    await page.evaluate(() => {
      window.__mockInvokeHandlers.scan_directory = () => new Promise((resolve) => {
        window.__endScan = () => resolve({ demos: [], unchanged: 0, copies: [], cancelled: true });
      });
      window.__mockInvokeHandlers.cancel_scan = () => null;
      document.querySelector('#add-folder-btn').click();
    });
    await expect(cancel).toBeVisible();
  };
  await scan();
  await cancel.press('Enter');
  await expect(cancel).toBeHidden();
  await expect(search).toBeFocused();
  await page.evaluate(() => window.__endScan());
  await expect(pane(page).locator('.demos-scan-close')).toBeVisible();

  await scan();
  await cancel.focus();
  await page.evaluate(() => window.__endScan());
  await expect(cancel).toBeHidden();
  await expect(search).toBeFocused();

  // Another window up in front blurs the button too, and it is still the page's focus.
  await scan();
  await cancel.focus();
  await cancel.evaluate((el) => el.dispatchEvent(new FocusEvent('blur')));
  await page.evaluate(() => window.__endScan());
  await expect(cancel).toBeHidden();
  await expect(search).toBeFocused();

  // One that ends while the focus is elsewhere leaves it there.
  await scan();
  await cancel.focus();
  await pane(page).locator('.demos-filters-btn').focus();
  await page.evaluate(() => window.__endScan());
  await expect(cancel).toBeHidden();
  await expect(pane(page).locator('.demos-filters-btn')).toBeFocused();
});

test('a big number has its commas wherever the list says one', async ({ page }) => {
  const list = makeList().filter((d) => !d.missing);
  const small = { player_index: 2, start_index: 0, end_index: 1, kill_count: 2, kills: [[1, 1, 'k98']], viewdemo_times: [1], target_player: 'm00cat' };
  const big = { ...list[1], streaks: Array.from({ length: 1204 }, (_, i) => ({ ...small, kills: [[i, i * 5, 'k98']], selected: i < 1100 })) };
  await bootList(page, { demos: [list[0], big], free: 13_255_987_000_000 });
  await page.evaluate(() => Object.assign(window.__mockInvokeHandlers, {
    files_exist: ({ paths }) => paths.map(() => true),
    check_running_game: () => ({ state: 'match', pid: 1 }),
    check_engine_processes: () => true,
    start_highlight_review: ({ highlights }) => ({ count: highlights.length, launched: false, pid: 1 }),
  }));
  const card = cards(page).filter({ hasText: NAMES.LONG });
  await expect(card.locator('.demo-card-word').first()).toHaveText('1,204 highlights');
  await expect(card.locator('.demo-card-ticked')).toHaveText('1,100 ticked');
  await expect(card.getByRole('img', { name: 'Review: 1,204 not reviewed, 0 Keep, 0 Maybe, 0 Skip', exact: true })).toHaveText('1,204 / 0 / 0 / 0');
  await expect(pane(page).locator('.demos-key')).toHaveText('Review– 1,206 / K 2 / M 0 / S 1');
  await expect(pane(page).locator('.demos-foot')).toContainText('2 demos · 1,209 highlights · 1,100 ticked for capture');
  await box(page, '#master-group-by-select').selectOption('map');
  await expect(page.locator('#master-demo-table .queue-heading-text').last()).toHaveText('dod_donner · 1 demo, 1,204 highlights');
  // The capture bar's sizes too, and bare again with today's look.
  const sizes = async (required, free) => {
    await expect(page.locator('#footer-required-space')).toHaveText(required);
    await expect(page.locator('#export-pool-free-indicator')).toHaveText(`Capture Output Free: ${free} GB`);
  };
  await sizes(/ \d,\d{3}\.\d\d GB$/, '12,345.6');
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await sizes(/ \d{4}\.\d\d GB$/, '12345.6');
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await sizes(/ \d,\d{3}\.\d\d GB$/, '12,345.6');
  await page.locator('#review-highlights-btn').click();
  await expect(page.locator('#review-highlights-btn')).toHaveText('Review 1,209 highlights');
  await expect(page.locator('.toast').last()).toContainText('Reviewing 1,209 highlights in Day of Defeat.');
});

test('a tick is a tick in every word of the page, and today\'s words are back with today\'s look', async ({ page }) => {
  await bootList(page);
  const all = page.locator('#master-select-all-cb');
  await expect(all).toHaveAttribute('title', 'Tick or untick every demo shown');
  const tick = page.getByRole('checkbox', { name: `Tick ${NAMES.LONG}` });
  await tick.check();
  await page.getByRole('button', { name: 'More for the list' }).click();
  await page.locator('.context-menu-item').filter({ hasText: 'Clear ticked demos' }).click();
  await expect(page.locator('#themed-confirm-modal, #clear-all-modal').filter({ visible: true })).toContainText('Clear Ticked Demos');
  await page.keyboard.press('Escape');
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  await expect(all).toHaveAttribute('title', 'Select/deselect all visible demos');
  await expect(page.getByRole('checkbox', { name: `Select ${NAMES.LONG}` })).toBeChecked();
});
