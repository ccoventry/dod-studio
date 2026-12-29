// The right-click menu of every text box (#1111) — driven against
// tests/e2e/text-box-menu.html. Paste reads the clipboard through the mocked
// `clipboard_text` command; the real one is Windows' own.
import { test, expect } from './fixtures.js';

test.use({ permissions: ['clipboard-read', 'clipboard-write'] });

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    window.__clipboard = 'dod_flash';
    window.__mockInvokeHandlers = { clipboard_text: () => window.__clipboard };
  });
  await page.goto('/tests/e2e/text-box-menu.html');
  await page.waitForFunction(() => window.__harnessReady === true);
});

const menu = (page) => page.locator('.context-menu');
const item = (page, label) => menu(page).locator('.context-menu-item', { hasText: label });
const dimmed = (page) => menu(page).locator('.context-menu-item.dimmed').allTextContents();
const copied = (page) => page.evaluate(() => navigator.clipboard.readText());

async function rightClickSelected(page, sel) {
  await page.locator(sel).focus();
  await page.locator(sel).selectText();
  await page.locator(sel).click({ button: 'right' });
  await expect(menu(page)).toBeVisible();
}

test('Copy and Cut take the selected text, and the box keeps the focus', async ({ page }) => {
  await rightClickSelected(page, '#plain');
  expect(await dimmed(page)).toEqual([]);
  await expect(page.locator('#plain')).toBeFocused();
  await item(page, 'Copy').click();
  await expect(menu(page)).toHaveCount(0);
  expect(await copied(page)).toBe('dod_anzio');
  await expect(page.locator('#plain')).toHaveValue('dod_anzio');

  await rightClickSelected(page, '#plain');
  await page.evaluate(() => navigator.clipboard.writeText(''));
  await item(page, 'Cut').click();
  expect(await copied(page)).toBe('dod_anzio');
  await expect(page.locator('#plain')).toHaveValue('');
  await expect(page.locator('#plain')).toBeFocused();
  await expect(page.locator('#changes')).toHaveText('0');
});

test('Paste replaces the selected text, Ctrl+Z brings it back, and leaving the box saves', async ({ page }) => {
  await rightClickSelected(page, '#plain');
  await item(page, 'Paste').click();
  await expect(page.locator('#plain')).toHaveValue('dod_flash');
  await page.keyboard.press('Control+z');
  await expect(page.locator('#plain')).toHaveValue('dod_anzio');
  await page.keyboard.press('Control+y');
  await expect(page.locator('#plain')).toHaveValue('dod_flash');
  await page.keyboard.press('Tab');
  await expect(page.locator('#changes')).toHaveText('1');
});

test('a pasted list goes on one line in a text box, and keeps its lines in a larger one', async ({ page }) => {
  await page.evaluate(() => { window.__clipboard = 'a\r\nb'; });
  await page.locator('#empty').click({ button: 'right' });
  expect(await dimmed(page)).toEqual(['Cut', 'Copy', 'Select all']);
  await item(page, 'Paste').click();
  await expect(page.locator('#empty')).toHaveValue('a b');

  await rightClickSelected(page, '#lines');
  await item(page, 'Paste').click();
  await expect(page.locator('#lines')).toHaveValue('a\nb');
});

test('an empty clipboard says so, and one that cannot be read says why', async ({ page }) => {
  await page.evaluate(() => { window.__clipboard = null; });
  await page.locator('#empty').click({ button: 'right' });
  await item(page, 'Paste').click();
  await expect(page.locator('.toast')).toHaveText(/There is no text on the clipboard to paste/);

  await page.evaluate(() => { window.__mockInvokeHandlers.clipboard_text = () => { throw 'another program is using it'; }; });
  await page.locator('#empty').click({ button: 'right' });
  await item(page, 'Paste').click();
  await expect(page.locator('.toast-error')).toHaveText(/Could not read the clipboard: another program is using it/);
  await expect(page.locator('#empty')).toHaveValue('');
});

test('Select all selects the text for the next right click', async ({ page }) => {
  await page.locator('#plain').click({ button: 'right' });
  await item(page, 'Select all').click();
  expect(await page.evaluate(() => String(getSelection()))).toBe('dod_anzio');
});

test('a read-only box only copies, and a password never leaves its box', async ({ page }) => {
  await rightClickSelected(page, '#fixed');
  expect(await dimmed(page)).toEqual(['Cut', 'Paste']);
  await item(page, 'Copy').click();
  expect(await copied(page)).toBe('D:/demos');

  await rightClickSelected(page, '#secret');
  expect(await dimmed(page)).toEqual(['Cut', 'Copy']);
});

test('nothing opens off a text box, or on one that is turned off', async ({ page }) => {
  for (const sel of ['#words', '#tick', '#off']) {
    await page.locator(sel).click({ button: 'right', force: true });
    await expect(menu(page)).toHaveCount(0);
  }
});

test('Shift+F10 opens it on its first item, and its keys stay out of the box', async ({ page }) => {
  await page.locator('#plain').focus();
  await page.locator('#plain').selectText();
  await page.locator('#plain').dispatchEvent('contextmenu', { button: 0, bubbles: true, cancelable: true });
  await expect(menu(page).locator('.context-menu-item.active')).toHaveText('Cut');
  await page.keyboard.press('ArrowDown');
  await expect(menu(page).locator('.context-menu-item.active')).toHaveText('Copy');
  await page.keyboard.press('Enter');
  await expect(menu(page)).toHaveCount(0);
  expect(await copied(page)).toBe('dod_anzio');
  await expect(page.locator('#plain')).toHaveValue('dod_anzio');
});

test('typing closes the menu and reaches the box', async ({ page }) => {
  await rightClickSelected(page, '#plain');
  await page.keyboard.press('x');
  await expect(menu(page)).toHaveCount(0);
  await expect(page.locator('#plain')).toHaveValue('x');
});

test('in a dialog the menu is over it, and Esc closes the menu alone', async ({ page }) => {
  await page.evaluate(() => window.__ask());
  await rightClickSelected(page, '#asked');
  const onTop = await item(page, 'Paste').evaluate((el) => {
    const { left, top } = el.getBoundingClientRect();
    return document.elementFromPoint(left + 4, top + 4) === el;
  });
  expect(onTop).toBe(true);
  await page.keyboard.press('Escape');
  await expect(menu(page)).toHaveCount(0);
  await expect(page.locator('#themed-confirm-modal')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('#themed-confirm-modal')).toBeHidden();
});

test('a right click on a searchable list box opens the menu and not the list', async ({ page }) => {
  const rows = page.locator('.search-select-option');
  await page.locator('#picker').click({ button: 'right' });
  await expect(menu(page)).toBeVisible();
  await expect(rows.first()).toBeHidden();
  await page.keyboard.press('Escape');

  // A later visit with Tab opens the list, and a right press on it picks nothing.
  await page.locator('#plain').focus();
  await page.locator('#picker').focus();
  await expect(rows.first()).toBeVisible();
  await rows.nth(1).click({ button: 'right' });
  await expect(menu(page)).toHaveCount(0);
  expect(await page.evaluate(() => window.__picks)).toEqual([]);
  await rows.nth(1).click();
  expect(await page.evaluate(() => window.__picks)).toEqual(['b']);
});
