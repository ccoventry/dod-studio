// Shift-click ranges and the group heading's checkbox (#2064, #2063).
// Master Queue: tests/e2e/match-groups.html (four demos; Group by Map gives
// dod_anzio x3 and dod_avalanche x1). Highlight Details: tests/e2e/detail-range.html
// (five highlights, the third a Skip row). See tests/e2e/README.md.
import { test, expect } from './fixtures.js';

const GROUPING = { matches: [], demos: [] };

async function gotoQueue(page) {
  await page.addInitScript((grouping) => {
    window.__mockInvokeHandlers = window.__mockInvokeHandlers || {};
    window.__mockInvokeHandlers.queue_match_groups = () => grouping;
  }, GROUPING);
  await page.goto('/tests/e2e/match-groups.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

const rowCb = (page, name) => page.locator('#master-demo-table-body tr', { hasText: name }).locator('td:first-child input[type=checkbox]');
const ticked = (page) => page.locator('#master-demo-table-body tr:not(.queue-match-header) td:first-child input[type=checkbox]')
  .evaluateAll((boxes) => boxes.map((b) => b.checked));
const headingCb = (page, n) => page.locator('.queue-heading-cb').nth(n);

test.describe('Master Queue shift-click', () => {
  test('a plain click ticks one row; shift-click ticks every row between', async ({ page }) => {
    await gotoQueue(page);
    // Queue order: h2_pov, other, h1_hltv, h1_pov.
    await rowCb(page, 'h2_pov.dem').check();
    expect(await ticked(page)).toEqual([true, false, false, false]);
    await rowCb(page, 'h1_hltv.dem').click({ modifiers: ['Shift'] });
    expect(await ticked(page)).toEqual([true, true, true, false]);
  });

  test('shift-click unticks the range too, and works upwards', async ({ page }) => {
    await gotoQueue(page);
    await rowCb(page, 'h1_pov.dem').check();
    await rowCb(page, 'h2_pov.dem').click({ modifiers: ['Shift'] });
    expect(await ticked(page)).toEqual([true, true, true, true]);
    await rowCb(page, 'h1_hltv.dem').uncheck();
    await rowCb(page, 'other.dem').click({ modifiers: ['Shift'] });
    expect(await ticked(page)).toEqual([true, false, false, true]);
  });

  test('follows the visible order, across group headings', async ({ page }) => {
    await gotoQueue(page);
    await page.selectOption('#master-group-by-select', 'map');
    // dod_anzio: h2_pov, h1_hltv, h1_pov; dod_avalanche: other.
    await rowCb(page, 'h2_pov.dem').check();
    await rowCb(page, 'other.dem').click({ modifiers: ['Shift'] });
    expect(await ticked(page)).toEqual([true, true, true, true]);
  });

  test('rows a filter hides are not touched by a range', async ({ page }) => {
    await gotoQueue(page);
    await page.locator('#demo-search-input').fill('h1_');
    await page.locator('#demo-search-input').dispatchEvent('input');
    await expect(page.locator('#master-demo-table-body tr')).toHaveCount(2);
    await rowCb(page, 'h1_hltv.dem').check();
    await rowCb(page, 'h1_pov.dem').click({ modifiers: ['Shift'] });
    await page.locator('#demo-search-input').fill('');
    await page.locator('#demo-search-input').dispatchEvent('input');
    expect(await ticked(page)).toEqual([false, false, true, true]);
  });
});

test.describe('Master Queue group heading checkbox', () => {
  test('ticks and unticks only its own group and shows the mixed state', async ({ page }) => {
    await gotoQueue(page);
    await page.selectOption('#master-group-by-select', 'map');
    await expect(page.locator('.queue-heading-cb')).toHaveCount(2);
    await expect(headingCb(page, 0)).toHaveAccessibleName(/^Select every demo in dod_anzio/);
    await headingCb(page, 0).check();
    expect(await ticked(page)).toEqual([true, true, true, false]);
    await expect(headingCb(page, 0)).toBeChecked();
    await expect(headingCb(page, 1)).not.toBeChecked();
    // One row of the group unticked: mixed.
    await rowCb(page, 'h1_hltv.dem').uncheck();
    expect(await headingCb(page, 0).evaluate((b) => [b.checked, b.indeterminate])).toEqual([false, true]);
    // The second group with one row ticked is all.
    await rowCb(page, 'other.dem').check();
    expect(await headingCb(page, 1).evaluate((b) => [b.checked, b.indeterminate])).toEqual([true, false]);
    // Ticking a mixed heading ticks the whole group; unticking clears only it.
    await headingCb(page, 0).check();
    expect(await ticked(page)).toEqual([true, true, true, true]);
    await headingCb(page, 0).uncheck();
    expect(await ticked(page)).toEqual([false, false, false, true]);
  });

  test('is reachable and works from the keyboard', async ({ page }) => {
    await gotoQueue(page);
    await page.selectOption('#master-group-by-select', 'map');
    await headingCb(page, 1).focus();
    await page.keyboard.press('Space');
    await expect(headingCb(page, 1)).toBeChecked();
    await expect(headingCb(page, 1)).toBeFocused();
    expect(await ticked(page)).toEqual([false, false, false, true]);
  });

  test('only ticks the demos the filters show', async ({ page }) => {
    await gotoQueue(page);
    await page.selectOption('#master-group-by-select', 'map');
    await page.locator('#demo-search-input').fill('h1_');
    await page.locator('#demo-search-input').dispatchEvent('input');
    await headingCb(page, 0).check();
    await page.locator('#demo-search-input').fill('');
    await page.locator('#demo-search-input').dispatchEvent('input');
    expect(await ticked(page)).toEqual([false, true, true, false]);
  });
});

test.describe('Highlight Details shift-click', () => {
  const boxes = (page) => page.locator('#detail-streaks-table .streak-select-cb');
  const selected = (page) => page.evaluate(() => window.__demo.streaks.map((s) => s.selected));

  async function gotoDetail(page) {
    await page.goto('/tests/e2e/detail-range.html');
    await page.waitForFunction(() => window.__harnessReady === true);
  }

  test('shift-click ticks the rows between, leaving a Skip row alone, and unticks them', async ({ page }) => {
    await gotoDetail(page);
    await boxes(page).nth(0).check();
    await boxes(page).nth(4).click({ modifiers: ['Shift'] });
    expect(await selected(page)).toEqual([true, true, false, true, true]);
    await expect(page.locator('#detail-select-all-cb')).toBeChecked();
    await boxes(page).nth(3).uncheck();
    await boxes(page).nth(0).click({ modifiers: ['Shift'] });
    expect(await selected(page)).toEqual([false, false, false, false, true]);
    expect(await page.evaluate(() => window.__dirty)).toBeGreaterThan(0);
  });

  test('a plain click still toggles one row', async ({ page }) => {
    await gotoDetail(page);
    await boxes(page).nth(0).check();
    await boxes(page).nth(3).check();
    expect(await selected(page)).toEqual([true, false, false, true, false]);
  });
});
