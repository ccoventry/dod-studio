// clip_relink.js: the list of the videos Find Moved Videos still didn't find
// (#1866). Pins that the result toast opens it, that each video shows where
// it was last, that nothing is ticked at first, and that forgetting the
// ticked ones takes them out of the project's list and the next scan, until
// the toast's Undo.
import { test, expect } from './fixtures.js';

async function loadHarness(page) {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = window.__mockInvokeHandlers || {};
    // Neither video is anywhere the scan looked.
    window.__mockInvokeHandlers.relink_rendered_clips = (args) => ({
      clips: (args?.clips || []).map(() => ({ path: null, found_by: 'missing', size_bytes: null, content_hash: null })),
      search_complete: true,
    });
  });
  await page.goto('/tests/e2e/find-moved-missing.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

test('the videos still not found are listed with where each was last, none ticked', async ({ page }) => {
  await loadHarness(page);
  await page.locator('#find-moved-videos-btn').click();
  await expect(page.locator('#toast-container')).toContainText('No moved videos found. 2 of 2 still not found.');
  await page.locator('#toast-container').getByRole('button', { name: 'Show them…' }).click();
  const dialog = page.locator('#moved-demos-modal');
  await expect(dialog.locator('h2')).toHaveText('Videos still not found');
  await expect(dialog).toContainText('they were last on E:.');
  await expect(dialog.locator('.moved-demos-list .moved-demos-name')).toHaveText(['dyelife_row11.mov', 'gskill_row12.mov']);
  await expect(dialog.locator('.moved-demos-list .moved-demos-folder').first()).toHaveText('last in E:\\Unsorted');
  await expect(dialog.locator('.moved-demos-list input:checked')).toHaveCount(0);
  await expect(page.locator('#moved-demos-use-btn')).toBeDisabled();
  await expect(page.locator('#moved-demos-use-btn')).toHaveText('Forget ticked');
  await page.locator('#moved-demos-cancel-btn').click();
  await expect(dialog).toHaveCount(0);
  expect(await page.evaluate(() => window.__dirty)).toBe(0);
});

test('forgetting a ticked video takes it out of the project and the next scan', async ({ page }) => {
  await loadHarness(page);
  await page.locator('#find-moved-videos-btn').click();
  await page.locator('#toast-container').getByRole('button', { name: 'Show them…' }).click();
  await page.locator('#moved-demos-modal .moved-demos-list label').first().click();
  await expect(page.locator('#moved-demos-use-btn')).toHaveText('Forget 1 of 2');
  await page.locator('#moved-demos-use-btn').click();
  await expect(page.locator('#toast-container')).toContainText('Forgot 1 video');
  expect(await page.evaluate(() => window.__dirty)).toBe(1);
  expect(await page.evaluate(() => window.__listedVideos())).toEqual(['E:\\Unsorted\\gskill_row12.mov']);
  await page.locator('#find-moved-videos-btn').click();
  await expect(page.locator('#toast-container')).toContainText('1 of 1 still not found.');
  const scans = await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'relink_rendered_clips'));
  expect(scans.at(-1).args.clips.map((c) => c.output_path)).toEqual(['E:\\Unsorted\\gskill_row12.mov']);
});

test('the forget toast\'s Undo lists the video again', async ({ page }) => {
  await loadHarness(page);
  await page.locator('#find-moved-videos-btn').click();
  await page.locator('#toast-container').getByRole('button', { name: 'Show them…' }).click();
  await page.locator('#moved-demos-modal .moved-demos-list label').first().click();
  await page.locator('#moved-demos-use-btn').click();
  await page.locator('#toast-container').getByRole('button', { name: 'Undo' }).click();
  await expect(page.locator('#toast-container')).toContainText('Undone: Find Moved Videos, Export Project to VEGAS and Export VEGAS Relink List… count that video again.');
  expect(await page.evaluate(() => window.__dirty)).toBe(2);
  expect(await page.evaluate(() => window.__listedVideos())).toEqual(['E:\\Unsorted\\dyelife_row11.mov', 'E:\\Unsorted\\gskill_row12.mov']);
});
