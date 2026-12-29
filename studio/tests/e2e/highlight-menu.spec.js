// The right-click menu on a highlight's line on the new look's Demos page
// (highlight_menu.js, #1111), in the real app shell. Which items it has and why one is
// dimmed is highlight_menu_items.test.js's; what is under a line new-highlights-side.spec.js's.
import { test, expect } from './fixtures.js';
import { NAMES, bootSide, makeDemos } from './new-highlights-side-data.js';

test.use({ permissions: ['clipboard-read', 'clipboard-write'] });

const lines = (page) => page.locator('#detail-streaks-list .highlights-item');
const words = (line) => line.locator('.highlights-words');
const menu = (page) => page.locator('.context-menu');
const item = (page, label) => menu(page).getByRole('menuitem', { name: label });
const active = (page) => menu(page).locator('.context-menu-item.active');
const calls = (page, cmd) => page.evaluate((name) => window.__mockInvocations.filter((i) => i.cmd === name).map((i) => i.args), cmd);

test('a right click anywhere on a line opens its menu, and changes nothing by itself', async ({ page }) => {
  await bootSide(page);
  const line = lines(page).nth(1);
  for (const part of [words(line), line.locator('.highlights-watch'), line.locator('[data-mark="Skip"]')]) {
    await part.click({ button: 'right' });
    await expect(menu(page)).toHaveAccessibleName('Actions for Highlight 2');
    await expect(line).toHaveClass(/context-target/);
    await expect(line).not.toHaveClass(/highlights-is-open/);
    await page.keyboard.press('Escape');
    await expect(menu(page)).toHaveCount(0);
    await expect(line).not.toHaveClass(/context-target/);
  }
  await expect(line.locator('[data-mark="Keep"]')).toHaveAttribute('aria-pressed', 'true');
});

test('Copy Time copies the time the line says, which can be selected too', async ({ page }) => {
  await bootSide(page);
  const line = lines(page).nth(1);
  await expect(line.locator('.highlights-time')).toHaveText('6:50');
  await words(line).click({ button: 'right' });
  await item(page, 'Copy Time (6:50)').click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('6:50');
  await expect(page.locator('.toast').last()).toContainText('Time copied to clipboard.');
  const box = await line.locator('.highlights-time').boundingBox();
  await page.mouse.move(box.x + 1, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width + 1, box.y + box.height / 2, { steps: 4 });
  await page.mouse.up();
  expect(await page.evaluate(() => String(window.getSelection()))).toBe('6:50');
  await expect(line).not.toHaveClass(/highlights-is-open/);
});

test('Add a note opens the line in its note, and Edit the note goes to the one there', async ({ page }) => {
  await bootSide(page);
  const line = lines(page).nth(0);
  await words(line).click({ button: 'right' });
  await item(page, 'Add a note').click();
  await expect(line).toHaveClass(/highlights-is-open/);
  const note = line.locator('.streak-notes-input');
  await expect(note).toBeFocused();
  await page.keyboard.type('Opening frag');
  await words(line).click({ button: 'right' });
  await item(page, 'Edit the note').click();
  await expect(note).toBeFocused();
  await expect(note).toHaveValue('Opening frag');
  // The box's own right click belongs to its text.
  await note.click({ button: 'right' });
  await expect(menu(page)).toHaveCount(0);
});

test('Tick for capture puts it on the Clips page, and Open in Clips opens it there', async ({ page }) => {
  await bootSide(page);
  const line = lines(page).nth(4);
  await words(line).click({ button: 'right' });
  await expect(item(page, 'Open in Clips')).toHaveAttribute('aria-disabled', 'true');
  await item(page, 'Tick for capture').click();
  await expect(line.locator('.highlights-state')).toHaveText('In Clips');
  await words(line).click({ button: 'right' });
  await item(page, 'Untick for capture').click();
  await expect(line.locator('.highlights-state-word')).toBeHidden();
  await words(line).click({ button: 'right' });
  await item(page, 'Tick for capture').click();
  await words(line).click({ button: 'right' });
  await item(page, 'Open in Clips').click();
  await expect(page.locator('.shell-item[data-page="clips"]')).toHaveAttribute('aria-current', 'page');
  await expect(page.locator('.clip-is-open')).toHaveCount(1);
});

test('the folder and the Analyzer are of the demo the highlight is in', async ({ page }) => {
  await bootSide(page);
  const [{ path }] = makeDemos();
  await words(lines(page).first()).click({ button: 'right' });
  await item(page, 'Open Folder in Explorer').click();
  await expect.poll(() => calls(page, 'reveal_in_explorer')).toEqual([{ path }]);
  await words(lines(page).first()).click({ button: 'right' });
  await item(page, 'Open in Demo Analyzer').click();
  await expect(page.locator('#analyzer-tab-content')).toBeVisible();
  expect(JSON.stringify(await page.evaluate(() => window.__mockInvocations.filter((i) => /analy/.test(i.cmd))))).toContain(NAMES.AVALANCHE);
});

for (const key of ['Shift+F10', 'ContextMenu']) {
  test(`${key} opens it under what has the focus, and Esc gives the focus back`, async ({ page }) => {
    await bootSide(page);
    const watch = lines(page).nth(2).locator('.highlights-watch');
    await watch.focus();
    await page.keyboard.press(key);
    await expect(menu(page)).toHaveCount(1);
    await expect(menu(page)).toHaveAccessibleName('Actions for Highlight 3');
    await expect(active(page)).toHaveText('Open in Clips');
    const [under, at] = [await watch.boundingBox(), await menu(page).boundingBox()];
    expect(Math.abs(at.y - (under.y + under.height))).toBeLessThan(10);
    await page.keyboard.press('ArrowDown');
    await expect(active(page)).toHaveText('Open in Demo Analyzer');
    await page.keyboard.press('Escape');
    await expect(menu(page)).toHaveCount(0);
    await expect(watch).toBeFocused();
  });
}
