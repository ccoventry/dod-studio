// review_library.js (#848) — driven against tests/e2e/review-library.html.
// See tests/e2e/README.md for what this style of test covers.
import { test, expect } from './fixtures.js';

const KEY = '4096:00ff';
const KILLS = [[100, 1, 'K98'], [200, 3, 'K98'], [300, 5, 'BAR']];
const highlight = (extra = {}) => ({ player_index: 3, target_player: 'm00cat', source_key: KEY, kills: KILLS, ...extra });

async function gotoHarness(page) {
  await page.goto('/tests/e2e/review-library.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

/** Marks saved earlier, as a review with no project left them. */
async function saveEarlierMark(page) {
  await page.evaluate((h) => window.__addDemo({ path: 'C:/demos/first.dem', streaks: [h] }), highlight());
  await page.evaluate(async () => {
    window.__demos[0].streaks[0].curation = 'Keep';
    window.__demos[0].streaks[0].notes = 'the triple';
    window.__sync();
    await window.__flush();
  });
  await page.evaluate(() => window.__demos.splice(0));
}

test.describe('review_library', () => {
  test('a mark made with no project is saved under the demo contents', async ({ page }) => {
    await gotoHarness(page);
    await saveEarlierMark(page);
    const lib = await page.evaluate(() => window.__library);
    expect(lib[KEY].name).toBe('first.dem');
    expect(lib[KEY].highlights['3#100#300']).toMatchObject({ curation: 'Keep', notes: 'the triple' });
  });

  test('with no project, a copy a scan adds gets the marks without a question', async ({ page }) => {
    await gotoHarness(page);
    await saveEarlierMark(page);
    await page.evaluate((h) => window.__addDemo({ path: 'E:/elsewhere/renamed.dem', streaks: [h] }), highlight());
    await expect(page.locator('#themed-confirm-modal')).toBeHidden();
    const mark = await page.evaluate(() => window.__demos[0].streaks[0].curation);
    expect(mark).toBe('Keep');
    await expect(page.locator('#toast-container')).toContainText('Brought in your saved Review marks: 1 highlight in renamed.dem.');
  });

  test('in an open project it asks, names the demo, and brings them in on yes', async ({ page }) => {
    await gotoHarness(page);
    await saveEarlierMark(page);
    await page.evaluate((h) => { window.__project = true; window.__addDemo({ path: 'C:/project/match.dem', streaks: [h] }); }, highlight());
    await expect(page.locator('#themed-confirm-modal')).toBeVisible();
    await expect(page.locator('#themed-confirm-message')).toHaveText(
      '1 of these demos has Review marks you saved before (1 highlight). Bring them in?',
    );
    await expect(page.locator('#themed-confirm-details')).toContainText('match.dem');
    await page.locator('#themed-confirm-ok-btn').click();
    await expect.poll(() => page.evaluate(() => window.__demos[0].streaks[0].notes)).toBe('the triple');
  });

  test('Not now leaves the project as it was', async ({ page }) => {
    await gotoHarness(page);
    await saveEarlierMark(page);
    await page.evaluate((h) => { window.__project = true; window.__addDemo({ path: 'C:/project/match.dem', streaks: [h] }); }, highlight());
    await page.locator('#themed-confirm-cancel-btn').click();
    await expect(page.locator('#themed-confirm-modal')).toBeHidden();
    expect(await page.evaluate(() => window.__demos[0].streaks[0].curation)).toBeUndefined();
    expect(await page.evaluate(() => window.__brought.length)).toBe(0);
  });

  test.describe('a last save that keeps failing (#2439)', () => {
    /** A marked highlight whose save fails, and the last save under way. */
    async function closeWithAFailingSave(page) {
      await gotoHarness(page);
      await page.evaluate((h) => window.__addDemo({ path: 'C:/demos/first.dem', streaks: [h] }), highlight());
      await page.evaluate(() => {
        window.__save = window.__mockInvokeHandlers.review_library_update;
        window.__mockInvokeHandlers.review_library_update = () => { throw new Error('Could not save your Review marks: Access is denied.'); };
        window.__demos[0].streaks[0].curation = 'Keep';
        window.__sync();
        window.__flush().then((ended) => { window.__ended = ended; });
      });
      await expect(page.locator('#toast-container')).toContainText('Saving your Review marks…');
      await expect(page.locator('#themed-confirm-title')).toHaveText('Review marks not saved');
    }
    const ended = (page) => page.evaluate(() => window.__ended);

    test('says how many and why, and Try again saves the mark once it can', async ({ page }) => {
      await closeWithAFailingSave(page);
      await expect(page.locator('#themed-confirm-message')).toContainText('1 highlight');
      await expect(page.locator('#themed-confirm-details')).toContainText('Access is denied.');
      await expect(page.locator('#themed-confirm-ok-btn')).toBeHidden();
      await page.evaluate(() => { window.__mockInvokeHandlers.review_library_update = window.__save; });
      await page.getByRole('button', { name: 'Try again' }).click();
      await expect.poll(() => ended(page)).toBe(true);
      expect(await page.evaluate((key) => window.__library[key].highlights['3#100#300'].curation, KEY)).toBe('Keep');
    });

    test('Esc keeps Studio open', async ({ page }) => {
      await closeWithAFailingSave(page);
      await page.keyboard.press('Escape');
      await expect.poll(() => ended(page)).toBe(false);
      await expect(page.locator('#themed-confirm-modal')).toBeHidden();
    });

    test('going on without saving ends it', async ({ page }) => {
      await closeWithAFailingSave(page);
      await page.getByRole('button', { name: 'Go on without saving' }).click();
      await expect.poll(() => ended(page)).toBe(true);
      expect(await page.evaluate(() => window.__library)).toEqual({});
    });
  });
});
