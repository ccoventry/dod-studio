// Highlight Details' Notes box (#605) -- driven against
// tests/e2e/detail-notes.html. See tests/e2e/README.md.
import { test, expect } from './fixtures.js';

async function gotoHarness(page) {
  await page.goto('/tests/e2e/detail-notes.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

const notes = (page) => page.locator('#detail-streaks-list .streak-notes-input');

test.describe('Highlight Details notes', () => {
  test('a note is a wrapping, resizable box showing the text exactly', async ({ page }) => {
    await gotoHarness(page);
    const first = notes(page).first();
    await expect(first).toHaveJSProperty('tagName', 'TEXTAREA');
    await expect(first).toHaveValue('nice "flick" <then> a 2k through the door, long enough to wrap over a second line');
    await expect(first).toHaveCSS('resize', 'vertical');
    await expect(notes(page).nth(1)).toHaveValue('');
    await expect(notes(page).nth(1)).toHaveAttribute('placeholder', 'Add note...');
  });

  test('the box shows a long note whole, and grows with one being typed', async ({ page }) => {
    await gotoHarness(page);
    const fits = (box) => box.evaluate((el) => el.scrollHeight <= el.clientHeight + 1);
    const height = (box) => box.evaluate((el) => el.getBoundingClientRect().height);
    expect(await fits(notes(page).first())).toBe(true);
    const second = notes(page).nth(1);
    const before = await height(second);
    await second.click();
    await second.pressSequentially('one\ntwo\nthree');
    expect(await height(second)).toBeGreaterThan(before);
    expect(await fits(second)).toBe(true);
  });

  test('typing updates the highlight, and a newline stays in the note', async ({ page }) => {
    await gotoHarness(page);
    const second = notes(page).nth(1);
    await second.click();
    await second.type('first line');
    await second.press('Enter');
    await second.type('second line');
    expect(await page.evaluate(() => window.__demo.streaks[1].notes)).toBe('first line\nsecond line');
  });
});
