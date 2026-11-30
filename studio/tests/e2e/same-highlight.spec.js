// The same highlight in a Split Maps piece and its original (#1584): the
// original's rows say which piece highlight they are, Select All and Review
// leave them out, a tick by hand still works, and an HLTV demo of the same
// match is never a repeat. Driven against tests/e2e/same-highlight.html.
// See tests/e2e/README.md.
import { test, expect } from './fixtures.js';

async function gotoHarness(page) {
  await page.goto('/tests/e2e/same-highlight.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

const rows = (page) => page.locator('#detail-streaks-table tbody tr');
const badges = (page) => page.locator('#detail-streaks-table .same-highlight-badge');
const selected = (page, i) => page.evaluate((d) => window.__demos[d].streaks.map((s) => s.selected), i);

test.describe('Same highlight in a Split Maps piece', () => {
  test('each of the original\'s highlights names the piece\'s', async ({ page }) => {
    await gotoHarness(page);
    await expect(rows(page)).toHaveCount(3);
    await expect(badges(page)).toHaveText([
      'Same as highlight 1 in 3v3-round2-tensions-allies_dod_tensions.dem',
      'Same as highlight 2 in 3v3-round2-tensions-allies_dod_tensions.dem',
      'Same as highlight 3 in 3v3-round2-tensions-allies_dod_tensions.dem',
    ]);
    await expect(badges(page).first()).toHaveAttribute('title', /Split Maps piece/);
  });

  test('the piece and an HLTV demo of the same match carry no note', async ({ page }) => {
    await gotoHarness(page);
    await page.evaluate(() => window.__show(1));
    await expect(rows(page)).toHaveCount(3);
    await expect(badges(page)).toHaveCount(0);
    await page.evaluate(() => window.__show(2));
    await expect(badges(page)).toHaveCount(0);
  });

  test('Select All leaves the original\'s repeats unticked; a tick by hand still works', async ({ page }) => {
    await gotoHarness(page);
    // Nothing to tick, so the header box stays unticked: click, not check().
    await page.locator('#detail-select-all-cb').click();
    expect(await selected(page, 0)).toEqual([false, false, false]);
    await page.locator('#detail-streaks-table .streak-select-cb').first().check();
    expect(await selected(page, 0)).toEqual([true, false, false]);
    await page.evaluate(() => window.__show(1));
    await page.locator('#detail-select-all-cb').check();
    expect(await selected(page, 1)).toEqual([true, true, true]);
  });

  test('the original\'s mark and note were carried onto the piece', async ({ page }) => {
    await gotoHarness(page);
    const piece = await page.evaluate(() => window.__demos[1].streaks[1]);
    expect(piece.curation).toBe('Keep');
    expect(piece.notes).toBe('three K98');
    expect(await page.evaluate(() => window.__dirty)).toBe(1);
  });

  test('Review plays the piece\'s and the HLTV demo\'s highlights, not the original\'s', async ({ page }) => {
    await gotoHarness(page);
    await page.locator('#review-highlights-btn').click();
    await expect.poll(() => page.evaluate(() => window.__sent().length)).toBe(1);
    const [sent] = await page.evaluate(() => window.__sent());
    expect(sent.filter((h) => h.startsWith('3v3-round2-tensions-allies.dem'))).toEqual([]);
    expect(sent.filter((h) => h.startsWith('3v3-round2-tensions-allies_dod_tensions.dem'))).toHaveLength(3);
    expect(sent.filter((h) => h.startsWith('hltv-tensions.dem'))).toHaveLength(3);
  });

  test('a repeat ticked by hand is reviewed', async ({ page }) => {
    await gotoHarness(page);
    await page.locator('#detail-streaks-table .streak-select-cb').first().check();
    await page.evaluate(() => { window.__checked = [window.__demos[0].path]; });
    await page.locator('#review-highlights-btn').click();
    await expect.poll(() => page.evaluate(() => window.__sent().length)).toBe(1);
    const [sent] = await page.evaluate(() => window.__sent());
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatch(/^3v3-round2-tensions-allies\.dem:/);
  });
});
