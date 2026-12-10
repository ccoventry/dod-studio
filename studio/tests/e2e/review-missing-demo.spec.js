// Review reaching a demo whose file is missing (#1376): a pop-up asks, with
// Locate…, Use found copy (when a copy was found), Remove and Skip and keep
// reviewing; closing it cancels the review. Driven against
// tests/e2e/review-missing-demo.html. See tests/e2e/README.md.
import { test, expect } from '@playwright/test';

async function gotoHarness(page) {
  await page.goto('/tests/e2e/review-missing-demo.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

const modal = (page) => page.locator('#themed-confirm-modal');
const choice = (page, label) => modal(page).getByRole('button', { name: label, exact: true });
const queue = (page) => page.locator('#queue li');
const sent = (page) => page.evaluate(() => window.__sent());
const goneFromDisk = (page, name) => page.evaluate((n) => window.__disk.delete(`D:/tests/${n}`), name);
const review = (page) => page.click('#review-highlights-btn');

test.describe('Review with a missing demo', () => {
  test('asks with Locate, Remove and Skip, and with Use found copy only when a copy was found', async ({ page }) => {
    await gotoHarness(page);
    await goneFromDisk(page, 'a.dem');
    await review(page);
    await expect(modal(page)).toBeVisible();
    await expect(modal(page).locator('h2')).toHaveText('Demo not found');
    await expect(modal(page)).toContainText('a.dem');
    await expect(modal(page).locator('button:visible')).toHaveText(['Locate…', 'Remove', 'Skip and keep reviewing', 'Cancel review']);
  });

  test('offers Use found copy when a copy was found', async ({ page }) => {
    await gotoHarness(page);
    await goneFromDisk(page, 'a.dem');
    await page.evaluate(() => { window.__renamed['D:/tests/a.dem'] = 'D:/tests/ax.dem'; });
    await review(page);
    await expect(modal(page).locator('button:visible')).toHaveText(['Locate…', 'Use found copy', 'Remove', 'Skip and keep reviewing', 'Cancel review']);
  });

  test('Skip and keep reviewing reviews the others, keeps the row and logs it', async ({ page }) => {
    await gotoHarness(page);
    await goneFromDisk(page, 'a.dem');
    await review(page);
    await choice(page, 'Skip and keep reviewing').click();
    await expect(modal(page)).toBeHidden();
    await expect.poll(() => sent(page)).toEqual([['D:/tests/b.dem', 'D:/tests/c.dem']]);
    await expect(queue(page)).toHaveText(['a.dem (missing)', 'b.dem', 'c.dem']);
    const logged = await page.evaluate(() => window.__logged());
    expect(logged.filter((l) => l.includes('skipped a.dem'))).toHaveLength(1);
  });

  test('closing the pop-up cancels the review: nothing is sent', async ({ page }) => {
    await gotoHarness(page);
    await goneFromDisk(page, 'a.dem');
    await review(page);
    await choice(page, 'Cancel review').click();
    await expect(modal(page)).toBeHidden();
    expect(await sent(page)).toEqual([]);
    await expect(page.locator('#review-highlights-btn')).toBeEnabled();
  });

  test('Use found copy points the row at the copy and reviews it', async ({ page }) => {
    await gotoHarness(page);
    await goneFromDisk(page, 'a.dem');
    await page.evaluate(() => { window.__renamed['D:/tests/a.dem'] = 'D:/tests/ax.dem'; });
    await review(page);
    await choice(page, 'Use found copy').click();
    await expect.poll(() => sent(page)).toEqual([['D:/tests/ax.dem', 'D:/tests/b.dem', 'D:/tests/c.dem']]);
    await expect(queue(page).first()).toHaveText('ax.dem');
  });

  test('Remove takes the row out of the queue and reviews the rest', async ({ page }) => {
    await gotoHarness(page);
    await goneFromDisk(page, 'b.dem');
    await review(page);
    await choice(page, 'Remove').click();
    await expect.poll(() => sent(page)).toEqual([['D:/tests/a.dem', 'D:/tests/c.dem']]);
    await expect(queue(page)).toHaveText(['a.dem', 'c.dem']);
  });

  test('asks about each missing demo, one after the other', async ({ page }) => {
    await gotoHarness(page);
    await goneFromDisk(page, 'a.dem');
    await goneFromDisk(page, 'c.dem');
    await review(page);
    await expect(modal(page)).toContainText('a.dem');
    await choice(page, 'Skip and keep reviewing').click();
    await expect(modal(page)).toContainText('c.dem');
    await choice(page, 'Skip and keep reviewing').click();
    await expect.poll(() => sent(page)).toEqual([['D:/tests/b.dem']]);
  });

  test('Locate on the first offers the others near it, and asks about none of those used (#1964)', async ({ page }) => {
    await gotoHarness(page);
    await goneFromDisk(page, 'a.dem');
    await goneFromDisk(page, 'c.dem');
    await review(page);
    await page.evaluate(() => {
      window.__picked = 'E:/new/a.dem';
      window.__renamed['D:/tests/c.dem'] = 'E:/new/c.dem';
    });
    await choice(page, 'Locate…').click();
    const list = page.locator('#moved-demos-modal');
    await expect(list.locator('.moved-demos-list .moved-demos-name')).toHaveText(['c.dem']);
    await expect(modal(page)).toBeHidden();
    await list.locator('#moved-demos-use-btn').click();
    await expect.poll(() => sent(page)).toEqual([['E:/new/a.dem', 'D:/tests/b.dem', 'E:/new/c.dem']]);
    await expect(modal(page)).toBeHidden();
  });

  // a.dem and c.dem are gone, both found under E:/new, and a Look again for
  // them waits for the disk.
  async function lookHeld(page) {
    await gotoHarness(page);
    await goneFromDisk(page, 'a.dem');
    await goneFromDisk(page, 'c.dem');
    await page.evaluate(() => window.__markMissing());
    await page.evaluate(() => {
      ['a', 'c'].forEach((n) => { window.__renamed[`D:/tests/${n}.dem`] = `E:/new/${n}.dem`; });
      window.__hold = new Promise((resolve) => { window.__release = resolve; });
    });
    await page.click('#look-again-btn');
  }
  const movedList = (page) => page.locator('#moved-demos-modal');
  const looksEnded = (page) => page.waitForTimeout(600); // three polls of the list's wait

  test("a look that ends during Review's question waits for it, and the list comes after", async ({ page }) => {
    await lookHeld(page);
    await review(page);
    await expect(modal(page)).toContainText('a.dem');
    await page.evaluate(() => window.__release());
    await looksEnded(page);
    await expect(movedList(page)).toHaveCount(0);
    await choice(page, 'Cancel review').click();
    await expect(movedList(page).locator('.moved-demos-list .moved-demos-name')).toHaveText(['a.dem', 'c.dem']);
    await movedList(page).locator('#moved-demos-use-btn').click();
    await expect(queue(page)).toHaveText(['a.dem', 'b.dem', 'c.dem']);
    expect(await sent(page)).toEqual([]);
  });

  test("a look that ends while Review's Locate picks a file opens no list over the picker, and each dialog keeps to its rows", async ({ page }) => {
    await lookHeld(page);
    await review(page);
    await page.evaluate(() => {
      window.__picked = 'F:/mine/a.dem';
      window.__pickHold = new Promise((resolve) => { window.__pick = resolve; });
    });
    await choice(page, 'Locate…').click();
    await page.evaluate(() => window.__release());
    await looksEnded(page);
    await expect(movedList(page)).toHaveCount(0);
    await page.evaluate(() => window.__pick());
    // Review asks about c.dem at once, on top; a.dem is where it was located.
    await expect(modal(page)).toContainText('c.dem');
    await choice(page, 'Skip and keep reviewing').click();
    await expect.poll(() => sent(page)).toEqual([['F:/mine/a.dem', 'D:/tests/b.dem']]);
    await expect(movedList(page).locator('.moved-demos-list .moved-demos-name')).toHaveText(['c.dem']);
    await movedList(page).locator('#moved-demos-use-btn').click();
    await expect(queue(page)).toHaveText(['a.dem', 'b.dem', 'c.dem']);
  });

  test('says the search stopped early when it did, and to use Locate', async ({ page }) => {
    await gotoHarness(page);
    await goneFromDisk(page, 'a.dem');
    await page.evaluate(() => { window.__stopped.push('D:/tests/a.dem'); });
    await review(page);
    await expect(modal(page)).toContainText('stopped early');
    await expect(modal(page)).toContainText('Use Locate…');
  });
});
