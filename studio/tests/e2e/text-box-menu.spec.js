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

test('a letter, Delete or Backspace with the menu open changes nothing in the box', async ({ page }) => {
  await rightClickSelected(page, '#plain');
  for (const key of ['p', 'Delete', 'Backspace']) await page.keyboard.press(key);
  await expect(menu(page)).toBeVisible();
  await expect(page.locator('#plain')).toHaveValue('dod_anzio');
});

test('an AltGr character with the menu open is typing, not a shortcut', async ({ page }) => {
  await rightClickSelected(page, '#plain');
  const prevented = await page.locator('#plain').evaluate((el) => !el.dispatchEvent(new KeyboardEvent('keydown', {
    key: '@', ctrlKey: true, altKey: true, modifierAltGraph: true, bubbles: true, cancelable: true,
  })));
  expect(prevented).toBe(true);
  await expect(menu(page)).toBeVisible();
});

test('Ctrl+C, X, V and Z do their own work with the menu open, and close it', async ({ page }) => {
  const box = page.locator('#plain');
  const press = async (key) => {
    await box.click({ button: 'right' });
    await expect(menu(page)).toBeVisible();
    await page.keyboard.press(key);
    await expect(menu(page)).toHaveCount(0);
  };
  await box.focus();
  await box.selectText();
  await press('Control+c');
  expect(await copied(page)).toBe('dod_anzio');
  await box.selectText();
  await press('Control+x');
  await expect(box).toHaveValue('');
  await press('Control+v');
  await expect(box).toHaveValue('dod_anzio');
  await press('Control+z');
  await expect(box).toHaveValue('');
});

test("Enter held down after a pick doesn't reach the box, and the next press does", async ({ page }) => {
  await rightClickSelected(page, '#lines');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.down('Enter');
  await page.keyboard.down('Enter');
  await expect(menu(page)).toHaveCount(0);
  await expect(page.locator('#lines')).toHaveValue('one');
  await page.keyboard.up('Enter');
  await page.keyboard.press('Enter');
  await expect(page.locator('#lines')).toHaveValue('\n');
});

test('the box points a screen reader at the item the keys are on, only while the menu is open', async ({ page }) => {
  const box = page.locator('#plain');
  await box.focus();
  await box.dispatchEvent('contextmenu', { button: 0, bubbles: true, cancelable: true });
  await page.keyboard.press('End');
  const pointedAt = await box.evaluate((el) => document.getElementById(el.getAttribute('aria-activedescendant'))?.textContent);
  expect(pointedAt).toBe('Select all');
  expect(await box.evaluate((el) => document.getElementById(el.getAttribute('aria-controls'))?.className)).toBe('context-menu');
  await page.keyboard.press('Escape');
  await expect(box).not.toHaveAttribute('aria-activedescendant');
  await expect(box).not.toHaveAttribute('aria-controls');
});

test('Paste works in a number box and a password box, and gives what Ctrl+V gives', async ({ page }) => {
  await page.evaluate(() => { window.__clipboard = '240\r\n'; });
  await rightClickSelected(page, '#count');
  await item(page, 'Paste').click();
  await expect(page.locator('#count')).toHaveValue('240');
  await rightClickSelected(page, '#secret');
  await item(page, 'Paste').click();
  await expect(page.locator('#secret')).toHaveValue('240');

  await page.evaluate(() => navigator.clipboard.writeText('240\n'));
  await page.locator('#empty').focus();
  await page.keyboard.press('Control+v');
  await expect(page.locator('#empty')).toHaveValue('240');
});

test('a dialog that opens by itself closes the menu, and Esc answers the dialog', async ({ page }) => {
  await rightClickSelected(page, '#plain');
  await page.evaluate(() => window.__ask());
  await expect(menu(page)).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(page.locator('#themed-confirm-modal')).toBeHidden();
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

/** The box's text and where the cursor is in it. */
const state = (box) => box.evaluate((el) => ({ value: el.value, start: el.selectionStart, end: el.selectionEnd }));

for (const [what, text] of [
  ['blank lines, tabs and spaces', '\n\n  a\t b  \n\n\nc'],
  ['a line break at its end', 'a\nb\n'],
  ['only a line break', '\n'],
  ['text that looks like markup', '<b>a</b>\n&amp; <script>x</script>\n<br>'],
]) {
  test(`a paste of several lines with ${what} leaves the box as Ctrl+V does, and one Ctrl+Z takes it back`, async ({ page }) => {
    const box = page.locator('#lines');
    await page.evaluate((held) => { window.__clipboard = held.replaceAll('\n', '\r\n'); return navigator.clipboard.writeText(held); }, text);
    // An empty box, over all of its text, at its end, and in the middle of a line.
    for (const [value, from, to] of [['', 0, 0], ['one', 0, 3], ['one', 3, 3], ['one\ntwo', 5, 5]]) {
      const start = () => box.evaluate((el, [v, a, b]) => { el.focus(); el.value = v; el.setSelectionRange(a, b); }, [value, from, to]);
      await start();
      await page.keyboard.press('Control+v');
      await expect(box).not.toHaveValue(value);
      const byKeys = await state(box);

      await start();
      // The box scrolls back to its start, and a menu open by the time the page hears of that closes.
      await page.evaluate(() => new Promise((resolve) => { requestAnimationFrame(() => requestAnimationFrame(resolve)); }));
      await box.dispatchEvent('contextmenu', { button: 0, bubbles: true, cancelable: true });
      await item(page, 'Paste').click();
      await expect(box).not.toHaveValue(value);
      expect(await state(box)).toEqual(byKeys);
      await page.keyboard.press('Control+z');
      await expect(box).toHaveValue(value);
      await page.keyboard.press('Control+y');
      await expect(box).toHaveValue(byKeys.value);
    }
  });
}

test('a paste of 10,000 lines goes in at once, as one change of the box', async ({ page }) => {
  const text = Array(10000).fill('L 12/30/2026 - 19:20:00: World says hi').join('\n');
  await page.evaluate((held) => {
    window.__clipboard = held;
    window.__inputs = 0;
    document.querySelector('#lines').addEventListener('input', () => { window.__inputs += 1; });
  }, text);
  await rightClickSelected(page, '#lines');
  await item(page, 'Paste').click();
  // Line by line the page is stuck for minutes.
  await page.waitForFunction((n) => document.querySelector('#lines').value.length === n, text.length, { timeout: 15000 });
  expect(await page.locator('#lines').inputValue() === text).toBe(true);
  expect(await page.evaluate(() => window.__inputs)).toBe(1);
});
