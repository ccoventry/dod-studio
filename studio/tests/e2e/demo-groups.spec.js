// Demo groups (#1646): one half split where the recorder crashed and
// reconnected — driven against tests/e2e/demo-groups.html. See
// tests/e2e/README.md.
//
// Pins that a found split half is asked about once, in the needs-attention
// panel (#2065) naming its demos, with Group / Never for these and a dismiss for Not now; that Group badges the parts and saves the decision by file
// key; that the right-click menu ungroups and groups back; and that a set
// decided or put off isn't asked about again.
import { test, expect } from './fixtures.js';

const D = (name) => `C:\\demos\\${name}`;
// native::match_groups::Grouping, as serde sends it.
const GROUPING = {
  matches: [],
  demos: [],
  split_halves: [{
    paths: [D('h1_p1.dem'), D('h1_p2.dem'), D('h1_p3.dem')],
    map: 'dod_saints2_b2', recorder: '76561197963360241', recorder_name: 'dicE[: :]stealthlol',
    server: 'K@R - Atlanta', confidence: 'Strong',
    reason: 'part 2 starts 15 s after part 1 on the server clock; scores 12-2 then 13-3',
  }],
};
const KEYS = ['1000-key0', '1001-key1', '1002-key2'];
const PATHS = [D('h1_p1.dem'), D('h1_p2.dem'), D('h1_p3.dem')];
const PROMPT = 'Look like one half of a match (dicE[: :]stealthlol, dod_saints2_b2, K@R - Atlanta)';

async function gotoHarness(page) {
  await page.addInitScript((grouping) => {
    window.__mockInvokeHandlers = window.__mockInvokeHandlers || {};
    window.__mockInvokeHandlers.queue_match_groups = () => grouping;
  }, GROUPING);
  await page.goto('/tests/e2e/demo-groups.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate(() => window.__regroup());
}

const prompt = (page) => page.locator('#queue-attention-rows .queue-attention-row[data-kind="group"]');
const row = (page, name) => page.locator('#master-demo-table-body tr', { hasText: name });
const badges = (page) => page.locator('.demo-group-badge');
const item = (page, label) => page.locator('.context-menu .context-menu-item', { hasText: label });
const groupRows = (page) => page.locator('#master-demo-table-body .queue-group-row');
// Opens every closed group, so its parts' rows (and badges) show.
async function openGroups(page) {
  for (const t of await page.locator('.demo-group-toggle[aria-expanded="false"]').all()) await t.click();
}
const state = (page) => page.evaluate(() => window.__groups.getState());

test('a found split half is asked about, and Group badges its parts in order', async ({ page }) => {
  await gotoHarness(page);
  await expect(prompt(page)).toHaveCount(1);
  await expect(prompt(page)).toContainText(PROMPT);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await expect(prompt(page)).toHaveCount(0);
  // One row for the half, its parts folded under it until opened.
  await expect(groupRows(page)).toHaveCount(1);
  await expect(groupRows(page)).toContainText('h1_p1.dem + 2 more (one half in 3 parts)');
  await expect(badges(page)).toHaveCount(0);
  await openGroups(page);
  await expect(badges(page)).toHaveText(['Part 1/3', 'Part 2/3', 'Part 3/3']);
  await expect(row(page, 'whole.dem').locator('.demo-group-badge')).toHaveCount(0);
  expect(await state(page)).toEqual([{ keys: KEYS, paths: PATHS, decision: 'grouped' }]);
  expect(await page.evaluate(() => window.__dirty())).toBe(1);
  // Decided: the next grouping asks nothing.
  await page.evaluate(() => window.__regroup());
  await expect(prompt(page)).toHaveCount(0);
});

test('Never for these is saved and never asked again', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Never for these' }).click();
  await expect(badges(page)).toHaveCount(0);
  expect(await state(page)).toEqual([{ keys: KEYS, paths: PATHS, decision: 'never' }]);
  await page.evaluate(() => window.__regroup());
  await expect(prompt(page)).toHaveCount(0);
});

test('Not now saves nothing and is not asked again in this window', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).locator('.queue-attention-dismiss').click();
  expect(await state(page)).toBeUndefined();
  await page.evaluate(() => window.__regroup());
  await expect(prompt(page)).toHaveCount(0);
});

test('the right-click menu ungroups a grouped half and groups it back', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await openGroups(page);
  await row(page, 'h1_p2.dem').click({ button: 'right' });
  await item(page, 'Ungroup this half').click();
  await expect(badges(page)).toHaveCount(0);
  expect((await state(page))[0].decision).toBe('never');
  await row(page, 'h1_p3.dem').click({ button: 'right' });
  await item(page, 'Group the parts of this half').click();
  await expect(badges(page)).toHaveCount(3);
  // A demo in no split half has neither item.
  await row(page, 'whole.dem').click({ button: 'right' });
  await expect(item(page, 'this half')).toHaveCount(0);
});

test('a renamed part keeps its group, found by its file key', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await page.evaluate(() => {
    const d = window.__demos[1];
    d.name = 'renamed.dem';
    d.path = 'D:\\moved\\renamed.dem';
    window.__groups.setState(window.__groups.getState());
  });
  await page.evaluate(() => window.__regroup());
  await openGroups(page);
  await expect(row(page, 'renamed.dem').locator('.demo-group-badge')).toHaveText('Part 2/3');
});

// #1741: a review plays a ticked part the search hides with its group.
test('a hidden part of a shown group keeps its place in the order Review takes', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await page.evaluate(() => { window.__demos[1].map_name = 'dod_anzio'; });
  await page.fill('#demo-search-input', 'saints');
  await openGroups(page);
  await expect(row(page, 'h1_p3.dem')).toHaveCount(1);
  await expect(row(page, 'h1_p2.dem')).toHaveCount(0);
  const order = await page.evaluate(
    async (paths) => (await import('/src/master_pane.js')).inQueueOrder(paths), [D('whole.dem'), ...PATHS].reverse(),
  );
  expect(order).toEqual([...PATHS, D('whole.dem')]);
});

test('a set resting on the server clock alone is asked about as less sure', async ({ page }) => {
  await page.addInitScript((grouping) => {
    window.__mockInvokeHandlers = window.__mockInvokeHandlers || {};
    window.__mockInvokeHandlers.queue_match_groups = () => ({
      ...grouping, split_halves: grouping.split_halves.map((h) => ({ ...h, confidence: 'Likely' })),
    });
  }, GROUPING);
  await page.goto('/tests/e2e/demo-groups.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate(() => window.__regroup());
  await expect(prompt(page)).toContainText('h1_p1.dem, h1_p2.dem, h1_p3.dem');
  await expect(prompt(page)).toContainText('May be one half of a match');
  await expect(prompt(page)).toContainText('going by the server clock alone');
});

test('a part removed while the question is up: the question goes and nothing is saved', async ({ page }) => {
  await gotoHarness(page);
  await expect(prompt(page)).toHaveCount(1);
  // The queue empties: its regroup answers nothing, and the question goes.
  await page.evaluate(() => { window.__demos.splice(0, window.__demos.length); return window.__regroup(); });
  await expect(prompt(page)).toHaveCount(0);
  expect(await state(page)).toBeUndefined();
});

test('a part removed while the question is up: Group then saves nothing', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => { window.__demos.splice(1, 1); });
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await expect(badges(page)).toHaveCount(0);
  expect(await state(page)).toBeUndefined();
});

test('the question names each demo file', async ({ page }) => {
  await gotoHarness(page);
  await expect(prompt(page).locator('.queue-attention-demo')).toHaveText('h1_p1.dem, h1_p2.dem, h1_p3.dem');
});

test('the bar counts the demos and the group to make', async ({ page }) => {
  await gotoHarness(page);
  await expect(page.locator('#queue-attention-text')).toHaveText('⚠ 3 demos need attention: 1 to group');
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await expect(page.locator('#queue-attention-bar')).toBeHidden();
});

test('a group row has a visible Ungroup, which takes the group apart', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await expect(prompt(page)).toHaveCount(0);
  await groupRows(page).first().getByRole('button', { name: 'Ungroup' }).click();
  await expect(groupRows(page)).toHaveCount(0);
  await expect(prompt(page)).toHaveCount(0);
});

test('Ungroup does not select the group row', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await groupRows(page).first().getByRole('button', { name: 'Ungroup' }).click();
  expect(await page.evaluate(() => window.__selected)).toBeUndefined();
});

test('a part leaving the queue takes the group question off the list at the next draw', async ({ page }) => {
  await gotoHarness(page);
  await expect(prompt(page)).toHaveCount(1);
  await page.evaluate(() => { window.__demos.splice(1, 1); window.__render(); });
  await expect(prompt(page)).toHaveCount(0);
});

test('the question waits out Rescan Recent Sessions, then shows for the session it reopens', async ({ page }) => {
  await page.addInitScript(() => { window.__quiet = true; });
  await gotoHarness(page);
  await expect(prompt(page)).toHaveCount(0);
  await page.evaluate(() => {
    window.__quiet = false;
    window.__groups.setState(undefined); // the reopened session's load
  });
  await page.evaluate(() => window.__regroup());
  await expect(prompt(page)).toHaveCount(1);
});

test('a grouped half that grows a part replaces its group, never a second one', async ({ page }) => {
  await page.addInitScript((grouping) => {
    window.__mockInvokeHandlers = window.__mockInvokeHandlers || {};
    window.__mockInvokeHandlers.queue_match_groups = () => (window.__grown ? grouping : {
      ...grouping, split_halves: [{ ...grouping.split_halves[0], paths: [grouping.split_halves[0].paths[0], grouping.split_halves[0].paths[2]] }],
    });
  }, GROUPING);
  await page.goto('/tests/e2e/demo-groups.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate(() => window.__regroup());
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await openGroups(page);
  await expect(badges(page)).toHaveText(['Part 1/2', 'Part 2/2']);
  await page.evaluate(() => { window.__grown = true; return window.__regroup(); });
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await openGroups(page);
  await expect(badges(page)).toHaveText(['Part 1/3', 'Part 2/3', 'Part 3/3']);
  await expect(groupRows(page)).toHaveCount(1);
  expect(await state(page)).toEqual([{ keys: KEYS, paths: PATHS, decision: 'grouped' }]);
});

test('a folded group flags a part that shows a warning on its own row', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await expect(groupRows(page).locator('.demo-group-attention')).toHaveCount(0);
  await page.evaluate(() => { window.__demos[1].missing = true; return window.__regroup(); });
  await expect(groupRows(page).locator('.demo-group-attention')).toHaveText('1 part to check');
});

test('clicking a folded group selects its first part', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await groupRows(page).click();
  expect(await page.evaluate(() => window.__selected)).toBe('h1_p1.dem');
});

const groupCells = (page) => groupRows(page).locator('td').evaluateAll((tds) => tds.map((td) => td.textContent.trim()));

test('the group row adds up its parts: highlights and ticked ones', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  const cells = await groupCells(page);
  // Parts 1-3 hold 1, 2 and 3 highlights; parts 2 and 3 have one ticked each.
  expect(cells[2]).toBe('6');
  expect(cells[3]).toBe('2');
  // None ticked is a grey that can be read, as a demo's own row has (part of #2273).
  await page.evaluate(() => {
    window.__demos.forEach((demo) => demo.streaks.forEach((streak) => { streak.selected = false; }));
    window.__render();
  });
  const selected = groupRows(page).locator('td').nth(3);
  await expect(selected).toHaveText('0');
  await expect(selected).toHaveAttribute('style', /color: var\(--text-muted\)/);
});

test('the arrow keys step through an open group and past it (review B1)', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await openGroups(page);
  // The harness keeps the Needs attention window open; the queue's arrows wait
  // while any window is.
  await page.locator('#queue-attention-modal').evaluate((el) => { el.style.display = 'none'; });
  await row(page, 'h1_p2.dem').click();
  await page.keyboard.press('ArrowDown');
  await expect.poll(() => page.evaluate(() => window.__selected)).toBe('h1_p3.dem');
  await page.keyboard.press('ArrowDown');
  await expect.poll(() => page.evaluate(() => window.__selected)).toBe('whole.dem');
  await page.keyboard.press('ArrowUp');
  await expect.poll(() => page.evaluate(() => window.__selected)).toBe('h1_p3.dem');
});

test('Up from an open group\'s first part goes on to the demo above the group (part of #2273)', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await openGroups(page);
  await page.locator('#queue-attention-modal').evaluate((el) => { el.style.display = 'none'; });
  await page.evaluate(() => {
    window.__demos.unshift({ ...window.__demos[3], name: 'above.dem', path: 'C:\\demos\\above.dem', file_key: '999-above', streaks: [] });
    window.__render();
  });
  await row(page, 'h1_p2.dem').click();
  await page.keyboard.press('ArrowUp');
  await expect.poll(() => page.evaluate(() => window.__selected)).toBe('h1_p1.dem');
  await page.keyboard.press('ArrowUp');
  await expect.poll(() => page.evaluate(() => window.__selected)).toBe('above.dem');
  await page.keyboard.press('ArrowDown');
  await expect.poll(() => page.evaluate(() => window.__selected)).toBe('h1_p1.dem');
});

test('the arrow keys in the Group by box change its choice, not the open demo (part of #2273)', async ({ page }) => {
  await gotoHarness(page);
  await page.locator('#queue-attention-modal').evaluate((el) => { el.style.display = 'none'; });
  await row(page, 'h1_p2.dem').click();
  await page.locator('#master-group-by-select').focus();
  await page.keyboard.press('ArrowDown');
  await expect(page.locator('#master-group-by-select')).toHaveValue('map');
  expect(await page.evaluate(() => window.__selected)).toBe('h1_p2.dem');
});

test('the group row ticks every part, and shows a part ticked inside it (review B5)', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  const checked = () => page.evaluate(async () => (await import('/src/master_pane.js')).getCheckedDemoPaths().map((p) => p.split(/[\\/]/).pop()).sort());
  await groupRows(page).locator('.demo-group-cb').check();
  expect(await checked()).toEqual(['h1_p1.dem', 'h1_p2.dem', 'h1_p3.dem']);
  await groupRows(page).locator('.demo-group-cb').uncheck();
  expect(await checked()).toEqual([]);
  // One part ticked inside the open group shows as a half tick on the folded row.
  await openGroups(page);
  await row(page, 'h1_p2.dem').locator('input[type=checkbox]').check();
  await page.locator('.demo-group-toggle').click();
  expect(await groupRows(page).locator('.demo-group-cb').evaluate((cb) => cb.indeterminate)).toBe(true);
});

test('the folded row has a menu: Ungroup, and Remove all parts (review B6)', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await groupRows(page).click({ button: 'right' });
  await expect(page.locator('.context-menu-item')).toHaveText([
    'Review this half', 'Open Folder in Explorer', 'Copy Demo Name', 'Ungroup this half', 'Remove all parts from Queue',
  ]);
  await item(page, 'Ungroup this half').click();
  await expect(groupRows(page)).toHaveCount(0);
  expect((await state(page))[0].decision).toBe('never');
});

test('Remove all parts from the folded row empties the group from the queue (review B6)', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await groupRows(page).click({ button: 'right' });
  await item(page, 'Remove all parts from Queue').click();
  await expect(page.locator('#master-demo-table-body tr')).toHaveCount(1);
  await expect(row(page, 'whole.dem')).toHaveCount(1);
});

test('Remove all parts keeps the whole group while a part is being split, and says why (#2137)', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await page.evaluate(() => window.__beginJob('h1_p2.dem', 'SPLIT'));
  await groupRows(page).click({ button: 'right' });
  await item(page, 'Remove all parts from Queue').click();
  await expect(page.locator('#toast-container')).toContainText('"h1_p2.dem" stays in the queue while it is being split or its maps are added. Remove it once that ends.');
  expect(await page.evaluate(() => window.__demos.map((d) => d.name))).toEqual(['h1_p1.dem', 'h1_p2.dem', 'h1_p3.dem', 'whole.dem']);
  await expect(groupRows(page)).toHaveCount(1);
  await page.evaluate(() => window.__endJob());
});

test('Remove all parts keeps the whole group when a part starts repairing while its confirm is open (#2137)', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  // Work on a part, so the remove asks first.
  await page.evaluate(() => { window.__demos[0].streaks[0].notes = 'keep'; });
  await groupRows(page).click({ button: 'right' });
  await item(page, 'Remove all parts from Queue').click();
  await expect(page.locator('#themed-confirm-modal')).toBeVisible();
  await page.evaluate(() => window.__beginJob('h1_p3.dem', 'REPAIR'));
  await page.locator('#themed-confirm-ok-btn').click();
  await expect(page.locator('#toast-container .toast-warning')).toHaveCount(1);
  await expect(page.locator('#toast-container .toast-warning')).toHaveText('The group was not removed. "h1_p3.dem" stays in the queue while it is being repaired or its repair is added. Remove it once that ends.');
  expect(await page.evaluate(() => window.__demos.map((d) => d.name))).toEqual(['h1_p1.dem', 'h1_p2.dem', 'h1_p3.dem', 'whole.dem']);
  await page.evaluate(() => window.__endJob());
});

test('removing a part keeps the group open and says a part is out of the queue (review B2, B8)', async ({ page }) => {
  await gotoHarness(page);
  await prompt(page).getByRole('button', { name: 'Group', exact: true }).click();
  await openGroups(page);
  await row(page, 'h1_p2.dem').locator('.list-editor-remove-btn').click();
  await expect(groupRows(page)).toContainText('one half in 3 parts');
  await expect(groupRows(page)).toContainText('1 part not in the queue');
  await expect(page.locator('.demo-group-toggle')).toHaveAttribute('aria-expanded', 'true');
  await expect(badges(page)).toHaveText(['Part 1/3', 'Part 3/3']);
});
