// The right-click menu of a group's heading in the demo queue (#1111:
// queue_heading_menu.js), in the real shell: the new look's ⋯, the keyboard,
// and Remove, which always asks first.
import { test, expect } from './fixtures.js';
import { pressMenuButton } from './menu_press.js';
import { NAMES, bootList, makeHalf } from './new-demos-list-data.js';

const headings = (page) => page.locator('#master-demo-table .queue-match-header');
const cards = (page) => page.locator('#master-demo-table-body .demo-card');
const item = (page, name) => page.locator('.context-menu-item').filter({ hasText: name });

async function byMap(page) {
  await bootList(page);
  await page.locator('#master-group-by-select').selectOption({ label: 'Map' });
  await expect(headings(page)).toHaveCount(6);
}

/** Once the page is still: a menu closes when it scrolls. */
async function still(page, node) {
  await node.scrollIntoViewIfNeeded();
  await page.evaluate(() => new Promise((resolve) => { requestAnimationFrame(() => requestAnimationFrame(resolve)); }));
}

test('Remove asks first, a No keeps the group, and a Yes removes only its demos', async ({ page }) => {
  await byMap(page);
  const before = await cards(page).count();
  const heading = headings(page).first();
  const under = Number((await heading.locator('.queue-heading-text').textContent()).match(/· (\d+) demo/)[1]);
  const remove = async () => {
    await still(page, heading);
    await heading.click({ button: 'right' });
    await item(page, 'Remove').click();
  };
  await remove();
  await expect(cards(page)).toHaveCount(before);
  const dialog = page.locator('#clear-all-modal:visible, #themed-confirm-modal:visible');
  await expect(dialog).toHaveCount(1);
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(cards(page)).toHaveCount(before);
  await remove();
  await dialog.locator('#clear-all-confirm-btn, #themed-confirm-ok-btn').click();
  await expect(cards(page)).toHaveCount(before - under);
  await expect(headings(page)).toHaveCount(5);
});

test('the ⋯ opens the menu, and the Menu key does from the group\'s tick box', async ({ page }) => {
  await byMap(page);
  const heading = headings(page).first();
  await pressMenuButton(heading.locator('.demo-card-menu'));
  await expect(page.locator('.context-menu-item')).toHaveText([/^Review th/, /^Remove th.* from (Queue|List)\.\.\.$/]);
  await page.keyboard.press('Escape');
  await heading.getByRole('checkbox').focus();
  await page.keyboard.press('Shift+F10');
  await expect(page.locator('.context-menu-item').first()).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(heading.getByRole('checkbox')).toBeFocused();
});

test('today\'s look has the menu and no ⋯', async ({ page }) => {
  await byMap(page);
  await page.evaluate(() => document.querySelector('#config-new-ui').click());
  const heading = headings(page).first();
  await expect(heading.locator('.demo-card-menu')).toBeHidden();
  // Before the keys: a right click right after a menu key counts as that key's own event (row_menu.js).
  await still(page, heading);
  await heading.click({ button: 'right' });
  await expect(item(page, 'Remove')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(item(page, 'Remove')).toHaveCount(0);
  // The menu's arrows are not the list's, which opens the next demo.
  const opened = page.locator('#master-demo-table-body tr.table-row-selected td:nth-child(2)');
  await page.locator('#master-demo-table-body tr', { hasText: NAMES.SINGLES }).locator('td:nth-child(2) > span').first().click();
  const name = await opened.textContent();
  await heading.getByRole('checkbox').focus();
  await page.keyboard.press('Shift+F10');
  await page.keyboard.press('ArrowDown');
  await expect(page.locator('.context-menu-item.active')).toHaveText(/^Remove/);
  await expect(opened).toHaveText(name);
  await page.keyboard.press('Escape');
  await expect(heading.getByRole('checkbox')).toBeFocused();
});

test('the other groups keep their ticks, on the boxes too, when one is removed', async ({ page }) => {
  await byMap(page);
  const last = cards(page).last();
  await last.getByRole('checkbox').check();
  const name = await last.locator('.demo-card-file').textContent();
  const heading = headings(page).first();
  await still(page, heading);
  await heading.click({ button: 'right' });
  await item(page, 'Remove').click();
  await page.locator('#clear-all-confirm-btn:visible, #themed-confirm-ok-btn:visible').click();
  await expect(headings(page)).toHaveCount(5);
  await expect(cards(page).filter({ hasText: name }).getByRole('checkbox')).toBeChecked();
  await expect(headings(page).last().getByRole('checkbox')).toBeChecked();
});

test('Remove is dimmed with the reason during a batch', async ({ page }) => {
  await byMap(page);
  await page.evaluate(() => window.__mockEmit('capture_status', { running: true }));
  const heading = headings(page).first();
  await still(page, heading);
  await heading.click({ button: 'right' });
  await expect(item(page, 'Remove')).toHaveAttribute('aria-disabled', 'true');
  await expect(item(page, 'Remove')).toHaveAttribute('title', /batch/i);
});

test('a group none of which has work on it is asked about plainly, and goes on a Yes', async ({ page }) => {
  await bootList(page, { demos: makeHalf() });
  await page.locator('#master-group-by-select').selectOption({ label: 'Map' });
  await still(page, headings(page).first());
  await headings(page).first().click({ button: 'right' });
  await item(page, 'Remove these 2 demos').click();
  await expect(page.locator('#themed-confirm-message')).toHaveText(/^Remove 2 demos under "dod_flash" from the (queue|list)\? The files stay on disk\.$/);
  await page.locator('#themed-confirm-ok-btn').click();
  await expect(cards(page)).toHaveCount(0);
});
