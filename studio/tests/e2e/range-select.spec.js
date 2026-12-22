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

test.describe('Queue ticks leave the list as it is (#2064, #2063)', () => {
  const selectedRows = (page) => page.locator('#master-demo-table-body tr.table-row-selected').allTextContents();

  test('a range tick and a heading tick keep the highlighted row on the demo that was clicked', async ({ page }) => {
    await gotoQueue(page);
    await page.selectOption('#master-group-by-select', 'map');
    // Drawn with no selection; open h1_hltv, then tick a range.
    await page.locator('#master-demo-table-body tr', { hasText: 'h1_hltv.dem' }).locator('.queue-name-cell').click();
    await rowCb(page, 'h2_pov.dem').check();
    await rowCb(page, 'h1_pov.dem').click({ modifiers: ['Shift'] });
    expect(await ticked(page)).toEqual([true, true, true, false]);
    const rows = await selectedRows(page);
    expect(rows).toHaveLength(1);
    expect(rows[0]).toContain('h1_hltv.dem');
    await headingCb(page, 1).check();
    const after = await selectedRows(page);
    expect(after).toHaveLength(1);
    expect(after[0]).toContain('h1_hltv.dem');
  });

  test('the boxes are updated in place: the clicked box keeps focus and no row is redrawn', async ({ page }) => {
    await gotoQueue(page);
    await rowCb(page, 'h2_pov.dem').check();
    await page.evaluate(() => { window.__before = [...document.querySelectorAll('#master-demo-table-body tr')]; });
    await rowCb(page, 'h1_pov.dem').click({ modifiers: ['Shift'] });
    expect(await page.evaluate(() => [...document.querySelectorAll('#master-demo-table-body tr')].every((tr, i) => tr === window.__before[i]))).toBe(true);
    await expect(rowCb(page, 'h1_pov.dem')).toBeFocused();
    expect(await ticked(page)).toEqual([true, true, true, true]);
  });

  test('a range over 5,000 rows is quick', async ({ page }) => {
    await gotoQueue(page);
    await page.evaluate(() => {
      const base = window.__demos[0];
      for (let i = 0; i < 5000; i += 1) window.__demos.push({ ...base, name: `bulk${i}.dem`, path: `C:\\demos\\bulk${i}.dem` });
      window.__render();
    });
    await rowCb(page, 'bulk0.dem').check();
    const ms = await page.evaluate(() => {
      const box = document.querySelectorAll('#master-demo-table-body input[type=checkbox]');
      const last = box[box.length - 1];
      const t = performance.now();
      last.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, shiftKey: true }));
      return performance.now() - t;
    });
    expect((await ticked(page)).filter(Boolean).length).toBeGreaterThan(4000);
    // The redraw this replaced took about 930 ms at this size.
    expect(ms).toBeLessThan(400);
  });

  test('the tick boxes say that Shift-click ranges', async ({ page }) => {
    await gotoQueue(page);
    await expect(rowCb(page, 'h1_pov.dem')).toHaveAttribute('title', /Shift-click/);
  });
});

test.describe('Queue ticks when the list changes between clicks', () => {
  test('rows added between two clicks are in the range; a removed anchor makes a plain tick', async ({ page }) => {
    await gotoQueue(page);
    // Queue order: h2_pov, other, h1_hltv, h1_pov.
    await rowCb(page, 'h2_pov.dem').check();
    await page.evaluate(() => {
      window.__demos.splice(1, 0, { ...window.__demos[0], name: 'added.dem', path: 'C:\\demos\\added.dem' });
      window.__render();
    });
    await rowCb(page, 'h1_hltv.dem').click({ modifiers: ['Shift'] });
    expect(await ticked(page)).toEqual([true, true, true, true, false]);
    // The anchor demo goes: the next shift-click is one plain tick.
    await page.evaluate(() => {
      window.__demos.splice(window.__demos.findIndex((d) => d.name === 'h1_hltv.dem'), 1);
      window.__render();
    });
    await rowCb(page, 'h1_pov.dem').click({ modifiers: ['Shift'] });
    expect(await ticked(page)).toEqual([true, true, true, true]);
    await rowCb(page, 'h1_pov.dem').click({ modifiers: ['Shift'] });
    await rowCb(page, 'h2_pov.dem').click({ modifiers: ['Shift'] });
    expect(await ticked(page)).toEqual([false, false, false, false]);
  });

  test('Shift+Space on a focused box makes the range and keeps focus there', async ({ page }) => {
    await gotoQueue(page);
    await rowCb(page, 'h2_pov.dem').check();
    await rowCb(page, 'h1_hltv.dem').focus();
    await page.keyboard.press('Shift+Space');
    expect(await ticked(page)).toEqual([true, true, true, false]);
    await expect(rowCb(page, 'h1_hltv.dem')).toBeFocused();
  });
});

test.describe('Queue ticks with a demo group', () => {
  const D = (name) => `C:\\demos\\${name}`;
  const GROUPED = {
    matches: [], demos: [],
    split_halves: [{
      paths: [D('h1_p1.dem'), D('h1_p2.dem'), D('h1_p3.dem')],
      map: 'dod_saints2_b2', recorder: '76561197963360241', recorder_name: 'stealth',
      server: 'K@R', confidence: 'Strong', reason: 'part 2 starts 15 s after part 1',
    }],
  };
  const groupCb = (page) => page.locator('.queue-group-row .demo-group-cb');
  const partCbs = (page) => page.locator('#master-demo-table-body tr:not(.queue-group-row) td:first-child input[type=checkbox]');

  async function gotoGrouped(page) {
    await page.addInitScript((grouping) => {
      window.__mockInvokeHandlers = window.__mockInvokeHandlers || {};
      window.__mockInvokeHandlers.queue_match_groups = () => grouping;
    }, GROUPED);
    await page.goto('/tests/e2e/demo-groups.html');
    await page.waitForFunction(() => window.__harnessReady === true);
    await page.evaluate(() => window.__regroup());
    await page.locator('#queue-attention-rows .queue-attention-row[data-kind="group"]').getByRole('button', { name: 'Group', exact: true }).click();
    await expect(page.locator('.queue-group-row')).toHaveCount(1);
  }

  test('a range ending outside a folded group ticks every part and the group box', async ({ page }) => {
    await gotoGrouped(page);
    // Folded: the group row, then whole.dem.
    await rowCb(page, 'whole.dem').check();
    expect(await groupCb(page).evaluate((b) => [b.checked, b.indeterminate])).toEqual([false, false]);
    await groupCb(page).check();
    expect(await groupCb(page).evaluate((b) => [b.checked, b.indeterminate])).toEqual([true, false]);
    await page.locator('.demo-group-toggle').click();
    expect(await partCbs(page).evaluateAll((b) => b.map((x) => x.checked))).toEqual([true, true, true, true]);
    // Untick one part with the group open: the group box turns mixed.
    await partCbs(page).nth(1).uncheck();
    expect(await groupCb(page).evaluate((b) => [b.checked, b.indeterminate])).toEqual([false, true]);
    // Shift-click from whole.dem up to the first part: every part between takes the state.
    await rowCb(page, 'whole.dem').uncheck();
    await partCbs(page).nth(0).click({ modifiers: ['Shift'] });
    expect(await partCbs(page).evaluateAll((b) => b.map((x) => x.checked))).toEqual([false, false, false, false]);
    expect(await groupCb(page).evaluate((b) => [b.checked, b.indeterminate])).toEqual([false, false]);
  });

  test('with a filter hiding one part, the group box is mixed and that part is untouched', async ({ page }) => {
    await gotoGrouped(page);
    await page.locator('.demo-group-toggle').click();
    await page.locator('#demo-search-input').fill('h1_p');
    await page.locator('#demo-search-input').dispatchEvent('input');
    await partCbs(page).nth(0).check();
    await partCbs(page).nth(2).click({ modifiers: ['Shift'] });
    await page.locator('#demo-search-input').fill('');
    await page.locator('#demo-search-input').dispatchEvent('input');
    expect(await partCbs(page).evaluateAll((b) => b.map((x) => x.checked))).toEqual([true, true, true, false]);
  });

  test('the group row\'s box is a start: a shift-click on the box below runs from the group\'s last part', async ({ page }) => {
    await gotoGrouped(page);
    await rowCb(page, 'whole.dem').check();
    await groupCb(page).check();
    // Unticks whole.dem, and the range from the group to it unticks the parts too.
    await rowCb(page, 'whole.dem').click({ modifiers: ['Shift'] });
    await page.locator('.demo-group-toggle').click();
    expect(await partCbs(page).evaluateAll((b) => b.map((x) => x.checked))).toEqual([false, false, false, false]);
  });

  test('ticking a group box or opening it keeps the row that was clicked highlighted', async ({ page }) => {
    await gotoGrouped(page);
    // As in the app, selecting a row does not redraw the queue.
    await page.evaluate(() => { window.__redrawOnSelect = false; });
    await page.locator('#master-demo-table-body tr', { hasText: 'whole.dem' }).locator('.queue-name-cell').click();
    await groupCb(page).check();
    await page.locator('.demo-group-toggle').click();
    const rows = await page.locator('#master-demo-table-body tr.table-row-selected').allTextContents();
    expect(rows).toHaveLength(1);
    expect(rows[0]).toContain('whole.dem');
  });
});

test.describe('Select All and the boxes around it (#2064, #2063)', () => {
  const selectAll = (page) => page.locator('#master-select-all-cb');
  const state = (box) => box.evaluate((b) => [b.checked, b.indeterminate]);
  const clearBtn = (page) => page.locator('#clear-selected-btn');
  const search = async (page, text) => {
    await page.locator('#demo-search-input').fill(text);
    await page.locator('#demo-search-input').dispatchEvent('input');
  };

  test('ticks only the shown rows in place, keeps the highlighted row and the row nodes', async ({ page }) => {
    await gotoQueue(page);
    await expect(clearBtn(page)).toBeDisabled();
    await search(page, 'h1_');
    await page.locator('#master-demo-table-body tr', { hasText: 'h1_hltv.dem' }).locator('.queue-name-cell').click();
    await page.evaluate(() => { window.__row = document.querySelector('#master-demo-table-body tr'); });
    await selectAll(page).check();
    await expect(page.locator('#master-demo-table-body tr.table-row-selected')).toContainText('h1_hltv.dem');
    expect(await page.evaluate(() => window.__row === document.querySelector('#master-demo-table-body tr'))).toBe(true);
    await search(page, '');
    expect(await ticked(page)).toEqual([false, false, true, true]);
    expect(await state(selectAll(page))).toEqual([false, true]);
    await expect(clearBtn(page)).toBeEnabled();
    await selectAll(page).click();
    expect(await ticked(page)).toEqual([true, true, true, true]);
    await selectAll(page).click();
    expect(await ticked(page)).toEqual([false, false, false, false]);
    await expect(clearBtn(page)).toBeDisabled();
  });

  test('with no rows shown it stays as clicked and the earlier ticks are kept', async ({ page }) => {
    await gotoQueue(page);
    await rowCb(page, 'other.dem').check();
    await search(page, 'no-such-demo');
    await selectAll(page).click();
    expect(await state(selectAll(page))).toEqual([false, false]);
    await search(page, '');
    expect(await ticked(page)).toEqual([false, true, false, false]);
  });

  test('the row boxes are named after their demo', async ({ page }) => {
    await gotoQueue(page);
    await expect(page.getByRole('checkbox', { name: /h1_pov/ })).toHaveCount(1);
  });

  test('sets a folded group\'s box, and ticking a group box or its arrow keeps the highlight', async ({ page }) => {
    await page.addInitScript((grouping) => {
      window.__mockInvokeHandlers = window.__mockInvokeHandlers || {};
      window.__mockInvokeHandlers.queue_match_groups = () => grouping;
    }, {
      matches: [], demos: [],
      split_halves: [{
        paths: ['C:\\demos\\h1_p1.dem', 'C:\\demos\\h1_p2.dem', 'C:\\demos\\h1_p3.dem'],
        map: 'dod_saints2_b2', recorder: '76561197963360241', recorder_name: 'stealth',
        server: 'K@R', confidence: 'Strong', reason: 'part 2 starts 15 s after part 1',
      }],
    });
    await page.goto('/tests/e2e/demo-groups.html');
    await page.waitForFunction(() => window.__harnessReady === true);
    await page.evaluate(() => window.__regroup());
    await page.locator('#queue-attention-rows .queue-attention-row[data-kind="group"]').getByRole('button', { name: 'Group', exact: true }).click();
    await expect(page.locator('.queue-group-row')).toHaveCount(1);
    await page.evaluate(() => { window.__redrawOnSelect = false; });
    const group = page.locator('.queue-group-row .demo-group-cb');
    await page.locator('#master-demo-table-body tr', { hasText: 'whole.dem' }).locator('.queue-name-cell').click();
    await selectAll(page).check();
    expect(await state(group)).toEqual([true, false]);
    await expect(page.locator('#master-demo-table-body tr.table-row-selected')).toContainText('whole.dem');
    await group.uncheck();
    expect(await state(selectAll(page))).toEqual([false, true]);
    await expect(page.locator('#master-demo-table-body tr.table-row-selected')).toContainText('whole.dem');
  });
});

test.describe('Queue ticks with a heading over a demo group', () => {
  const GROUPED = {
    matches: [], demos: [],
    split_halves: [{
      paths: ['C:\\demos\\h1_p1.dem', 'C:\\demos\\h1_p2.dem', 'C:\\demos\\h1_p3.dem'],
      map: 'dod_saints2_b2', recorder: '76561197963360241', recorder_name: 'stealth',
      server: 'K@R', confidence: 'Strong', reason: 'part 2 starts 15 s after part 1',
    }],
  };
  const groupCb = (page) => page.locator('.queue-group-row .demo-group-cb');
  const partCbs = (page) => page.locator('#master-demo-table-body tr:not(.queue-group-row) td:first-child input[type=checkbox]:not(.queue-heading-cb)');
  const state = (box) => box.evaluate((b) => [b.checked, b.indeterminate]);

  async function gotoGrouped(page) {
    await page.addInitScript((grouping) => {
      window.__mockInvokeHandlers = window.__mockInvokeHandlers || {};
      window.__mockInvokeHandlers.queue_match_groups = () => grouping;
    }, GROUPED);
    await page.goto('/tests/e2e/demo-groups.html');
    await page.waitForFunction(() => window.__harnessReady === true);
    await page.evaluate(() => window.__regroup());
    await page.locator('#queue-attention-rows .queue-attention-row[data-kind="group"]').getByRole('button', { name: 'Group', exact: true }).click();
    await expect(page.locator('.queue-group-row')).toHaveCount(1);
  }

  test('the heading ticks the folded group row, and untick one opened part leaves both mixed', async ({ page }) => {
    await gotoGrouped(page);
    await page.selectOption('#master-group-by-select', 'map');
    await expect(headingCb(page, 0)).toBeVisible();
    await headingCb(page, 0).check();
    expect(await state(groupCb(page))).toEqual([true, false]);
    expect(await state(headingCb(page, 0))).toEqual([true, false]);
    await page.locator('.demo-group-toggle').click();
    await partCbs(page).nth(0).uncheck();
    expect(await state(headingCb(page, 0))).toEqual([false, true]);
    expect(await state(groupCb(page))).toEqual([false, true]);
  });

  test('a range starting at a part hidden in a folded group starts at the whole group row', async ({ page }) => {
    await gotoGrouped(page);
    await page.locator('.demo-group-toggle').click();
    await partCbs(page).nth(1).check();
    await page.locator('.demo-group-toggle').click();
    await page.locator('#master-demo-table-body tr', { hasText: 'whole.dem' }).locator('td:first-child input[type=checkbox]').click({ modifiers: ['Shift'] });
    expect(await state(groupCb(page))).toEqual([true, false]);
    await page.locator('.demo-group-toggle').click();
    expect(await partCbs(page).evaluateAll((b) => b.map((x) => x.checked))).toEqual([true, true, true, true]);
  });
});

test.describe('A heading box is the start of the next shift-click (#2064, #2063)', () => {
  // Group by Map: dod_anzio = h2_pov, h1_hltv, h1_pov; dod_avalanche = other.
  async function gotoMapGroups(page) {
    await gotoQueue(page);
    await page.selectOption('#master-group-by-select', 'map');
    await expect(page.locator('.queue-heading-cb')).toHaveCount(2);
  }

  test('heading, then a shift-click below, runs from the heading\'s group', async ({ page }) => {
    await gotoMapGroups(page);
    await headingCb(page, 0).check();
    await rowCb(page, 'other.dem').click({ modifiers: ['Shift'] });
    expect(await ticked(page)).toEqual([true, true, true, true]);
  });

  test('heading, then a shift-click above, runs up to the group\'s far end', async ({ page }) => {
    await gotoMapGroups(page);
    await headingCb(page, 1).check();
    await rowCb(page, 'h2_pov.dem').click({ modifiers: ['Shift'] });
    expect(await ticked(page)).toEqual([true, true, true, true]);
  });

  test('a row low in the list, then a heading, then a shift-click between: the heading\'s group through that row only', async ({ page }) => {
    await gotoMapGroups(page);
    await rowCb(page, 'other.dem').check();
    await headingCb(page, 0).check();
    // Takes the clicked box's new state: h1_hltv was ticked, so the range unticks.
    await rowCb(page, 'h1_hltv.dem').click({ modifiers: ['Shift'] });
    expect(await ticked(page)).toEqual([true, false, false, true]);
  });

  test('Select All forgets the start: the next shift-click is a plain click', async ({ page }) => {
    await gotoMapGroups(page);
    await headingCb(page, 1).check();
    await page.locator('#master-select-all-cb').check();
    await rowCb(page, 'h2_pov.dem').click({ modifiers: ['Shift'] });
    expect(await ticked(page)).toEqual([false, true, true, true]);
  });

  test('Clear Selected\'s restore of the survivors forgets the start (setCheckedDemoPaths)', async ({ page }) => {
    await gotoMapGroups(page);
    await headingCb(page, 1).check();
    await page.evaluate(async () => { (await import('/src/master_pane.js')).setCheckedDemoPaths([]); });
    await rowCb(page, 'h2_pov.dem').click({ modifiers: ['Shift'] });
    const paths = await page.evaluate(async () => [...(await import('/src/master_pane.js')).getCheckedDemoPaths()]);
    expect(paths).toHaveLength(1);
    expect(paths[0]).toContain('h2_pov.dem');
  });

  test('the queue clear (clearCheckedPaths, what Clear Selected, Clear All and Clear Untracked run) forgets the start', async ({ page }) => {
    await gotoMapGroups(page);
    await headingCb(page, 1).check();
    await page.evaluate(async () => { (await import('/src/master_pane.js')).clearCheckedPaths(); });
    await rowCb(page, 'h2_pov.dem').click({ modifiers: ['Shift'] });
    // The set is what counts: the caller redraws the boxes after a queue clear.
    const paths = await page.evaluate(async () => [...(await import('/src/master_pane.js')).getCheckedDemoPaths()]);
    expect(paths).toHaveLength(1);
    expect(paths[0]).toContain('h2_pov.dem');
  });

  test('a heading is not a start any more once Group by scatters its demos', async ({ page }) => {
    await gotoMapGroups(page);
    await headingCb(page, 0).check();
    await page.selectOption('#master-group-by-select', 'player');
    // Group by Player: h2_pov, other, h1_pov, h1_hltv: the old heading's demos are scattered.
    const before = await ticked(page);
    await rowCb(page, 'h1_pov.dem').click({ modifiers: ['Shift'] });
    const after = await ticked(page);
    // A plain click changes only the clicked box.
    expect(after.filter((v, i) => v !== before[i])).toHaveLength(1);
  });

  test('a heading partly hidden by a filter: a shift-click inside what is left covers the drawn demos of the group', async ({ page }) => {
    await gotoMapGroups(page);
    await headingCb(page, 0).check();
    await page.locator('#demo-search-input').fill('h1_');
    await page.locator('#demo-search-input').dispatchEvent('input');
    // Drawn now: h1_hltv, h1_pov (anzio), both of the heading's group. The partly hidden
    // start from outside the group is covered by the unit tests (range_select.test.js).
    const before = await ticked(page);
    expect(before).toEqual([true, true]);
    await rowCb(page, 'h1_hltv.dem').click({ modifiers: ['Shift'] });
    expect(await ticked(page)).toEqual([false, false]);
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

  test('a range leaves a row left for a hand tick, and unticking clears it (#1584)', async ({ page }) => {
    await page.goto('/tests/e2e/same-highlight.html');
    await page.waitForFunction(() => window.__harnessReady === true);
    await page.evaluate(() => { window.__demos[0].streaks[1].curation = 'Skip'; window.__show(1); });
    const cbs = page.locator('#detail-streaks-table .streak-select-cb');
    const sel = () => page.evaluate(() => window.__demos[1].streaks.map((s) => s.selected));
    await cbs.nth(0).check();
    await cbs.nth(2).click({ modifiers: ['Shift'] });
    // Row 1 is a hand-tick row, so the range leaves it unticked.
    expect(await sel()).toEqual([true, false, true]);
    await cbs.nth(1).check();
    expect(await sel()).toEqual([true, true, true]);
    await cbs.nth(2).uncheck();
    await cbs.nth(0).click({ modifiers: ['Shift'] });
    expect(await sel()).toEqual([false, false, false]);
  });

  test('a range of rows all left for a hand tick logs nothing', async ({ page }) => {
    await page.goto('/tests/e2e/same-highlight.html');
    await page.waitForFunction(() => window.__harnessReady === true);
    const cbs = page.locator('#detail-streaks-table .streak-select-cb');
    await cbs.nth(0).check();
    await cbs.nth(2).click({ modifiers: ['Shift'] });
    expect(await page.evaluate(() => window.__demos[0].streaks.map((s) => s.selected))).toEqual([true, false, true]);
    expect((await page.evaluate(() => window.__logged())).filter((m) => m.includes('Shift-click'))).toHaveLength(0);
  });

  test('with the Player filter on one player, a range ticks only that player\'s rows', async ({ page }) => {
    await gotoDetail(page);
    await page.selectOption('#detail-player-filter', 'Ann');
    await expect(boxes(page)).toHaveCount(3);
    await boxes(page).nth(0).check();
    await boxes(page).nth(2).click({ modifiers: ['Shift'] });
    expect(await selected(page)).toEqual([true, false, false, false, true]);
    await page.selectOption('#detail-player-filter', '');
    await expect(boxes(page)).toHaveCount(5);
    expect(await selected(page)).toEqual([true, false, false, false, true]);
  });

  test('the highlight boxes are named by their row number', async ({ page }) => {
    await gotoDetail(page);
    await expect(page.getByRole('checkbox', { name: 'Select highlight 2' })).toHaveCount(1);
  });

  test('the highlight boxes say that Shift-click ranges', async ({ page }) => {
    await gotoDetail(page);
    await expect(boxes(page).nth(0)).toHaveAttribute('title', /Shift-click/);
  });
});
