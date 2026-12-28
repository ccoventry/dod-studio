// queue_marks_question.js (#1735): Add its maps on a demo whose first map's
// piece was in the queue already, with another mark on the same highlight.
// Driven against tests/e2e/queue-marks-question.html.
import { test, expect } from './fixtures.js';

const modal = (page) => page.locator('#themed-confirm-modal');
const queue = (page) => page.evaluate(() => window.__queue());

test.beforeEach(async ({ page }) => {
  await page.goto('/tests/e2e/queue-marks-question.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate(() => window.__addMaps());
  await expect(modal(page)).toBeVisible();
});

test("shows both marks with the old row still queued, and Use the old row's puts its mark on the piece", async ({ page }) => {
  await expect(page.locator('#themed-confirm-title')).toHaveText('Whose marks to use?');
  await expect(page.locator('#themed-confirm-details')).toContainText('New demo: Review: Keep; Note: "new"');
  await expect(page.locator('#themed-confirm-details')).toContainText('Old row: Review: Skip; Note: "old"');
  expect((await queue(page)).map(([name]) => name)).toContain('two.dem');
  await page.getByRole('button', { name: "Use the old row's" }).click();
  await expect(modal(page)).toBeHidden();
  await expect.poll(() => queue(page)).toEqual([['two_split1_anzio.dem', 'Skip: old / new'], ['two_split2_flash.dem']]);
});

test("Keep the new demo's leaves the piece's mark and joins the notes", async ({ page }) => {
  await page.getByRole('button', { name: "Keep the new demo's" }).click();
  await expect.poll(() => queue(page)).toEqual([['two_split1_anzio.dem', 'Keep: new / old'], ['two_split2_flash.dem']]);
});

test('Cancel leaves both rows and their marks as they were', async ({ page }) => {
  await page.locator('#themed-confirm-cancel-btn').click();
  await expect.poll(() => queue(page)).toEqual([['two.dem', 'Skip: old'], ['two_split1_anzio.dem', 'Keep: new']]);
  await expect(page.locator('#toast-container')).toContainText('two.dem stays in the queue with its marks');
});
