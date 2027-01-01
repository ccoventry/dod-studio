// Demos on Google Drive before the game plays them (#1993): one question, the
// folder the copies go to, the copy's progress, and the rows and the review
// afterwards. Driven against tests/e2e/local-copies.html. See
// tests/e2e/README.md.
import { test, expect } from './fixtures.js';

const DRIVE = ['G:\\My Drive\\DoD demos\\carp8.6draftharryaxis.dem', 'G:\\My Drive\\DoD demos\\KTP S8\\ktps8w1-harrington-m00cat.dem'];
const LOCAL = 'D:\\demos\\local.dem';
const COPIES = ['carp8.6draftharryaxis.dem', 'ktps8w1-harrington-m00cat.dem'].map((n) => `C:\\Games\\Half-Life\\dod\\${n}`);

const modal = (page) => page.locator('#local-copies-modal');
const sent = (page) => page.evaluate(() => window.__sent());
const calls = (page, cmd) => page.evaluate((c) => window.__calls(c), cmd);

async function review(page) {
  await page.goto('/tests/e2e/local-copies.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.click('#review-highlights-btn');
  await expect(modal(page)).toBeVisible();
}

test('one question lists every Google Drive demo and suggests the game folder', async ({ page }) => {
  await review(page);
  await expect(modal(page).locator('h2')).toHaveText('2 demos are on Google Drive');
  await expect(modal(page).locator('.local-copies-demo')).toHaveCount(2);
  await expect(modal(page).locator('.local-copies-demo').first()).toContainText('84.0 MB');
  await expect(page.locator('#local-copies-folder')).toHaveText('C:\\Games\\Half-Life\\dod');
  await expect(page.locator('#local-copies-room')).toHaveText('145.4 MB to copy, 212.40 GB free.');
  await expect(modal(page).locator('button')).toHaveText(['Change…', 'Copy to this PC', 'Play from Drive anyway', 'Cancel']);
  expect(await sent(page)).toEqual([]);
});

test('a question about many demos scrolls its list and keeps its buttons on screen', async ({ page }) => {
  await page.addInitScript(() => { window.__moreOnDrive = 30; });
  await review(page);
  await expect(modal(page).locator('h2')).toHaveText('32 demos are on Google Drive');
  const list = modal(page).locator('.local-copies-list');
  expect(await list.evaluate((el) => el.scrollHeight > el.clientHeight)).toBe(true);
  for (const id of ['change', 'copy', 'play', 'cancel']) {
    await expect(page.locator(`#local-copies-${id}-btn`)).toBeInViewport({ ratio: 1 });
  }
  const last = modal(page).locator('.local-copies-demo').last();
  await expect(last).not.toBeInViewport();
  await last.scrollIntoViewIfNeeded();
  await expect(last).toBeInViewport();
});

test('Copy to this PC shows the copy, points the rows at the copies and reviews those', async ({ page }) => {
  await page.addInitScript(() => { window.__copyHold = new Promise((resolve) => { window.__copyDone = resolve; }); });
  await review(page);
  await page.click('#local-copies-copy-btn');
  await expect(modal(page).locator('h2')).toHaveText('Copying 2 demos to this PC');
  await page.evaluate(() => window.__mockEmit('local_copy_progress', {
    step: 'copying', file: 'carp8.6draftharryaxis.dem', demo: 1, demos: 2, done_bytes: 50, total_bytes: 200,
  }));
  await expect(page.locator('#local-copies-status')).toContainText('carp8.6draftharryaxis.dem (1 of 2)');
  await expect(modal(page).locator('.progress-bar-fill')).toHaveAttribute('style', /width: 25%/);
  expect(await sent(page)).toEqual([]);
  await expect(page.locator('#queue li').first()).toHaveText(DRIVE[0]);

  await page.evaluate(() => window.__copyDone());
  await expect(modal(page)).toHaveCount(0);
  await expect(page.locator('#queue li')).toHaveText([...COPIES, LOCAL]);
  await expect.poll(() => sent(page)).toEqual([[...COPIES, LOCAL]]);
  const [job] = await calls(page, 'start_local_copies');
  expect(job.demos).toEqual([{ path: DRIVE[0], file_key: 'k-10', cut_off: false }, { path: DRIVE[1], file_key: 'k-20', cut_off: false }]);
  expect(job.taken).toEqual([...DRIVE, LOCAL]);
  expect(await page.evaluate(() => window.__folder())).toBe('C:\\Games\\Half-Life\\dod');

  // The rows are local now: nothing is asked again.
  await page.click('#review-highlights-btn');
  await expect.poll(async () => (await sent(page)).length).toBe(2);
  await expect(modal(page)).toHaveCount(0);
});

test('Play from Drive anyway reviews the originals and does not ask again', async ({ page }) => {
  await review(page);
  await page.click('#local-copies-play-btn');
  await expect.poll(() => sent(page)).toEqual([[...DRIVE, LOCAL]]);
  await page.click('#review-highlights-btn');
  await expect.poll(async () => (await sent(page)).length).toBe(2);
  await expect(modal(page)).toHaveCount(0);
  expect(await calls(page, 'start_local_copies')).toEqual([]);
});

test('Esc and Cancel start nothing', async ({ page }) => {
  await review(page);
  await page.keyboard.press('Escape');
  await expect(modal(page)).toHaveCount(0);
  await expect(page.locator('#review-highlights-btn')).toBeEnabled();
  await page.click('#review-highlights-btn');
  await page.click('#local-copies-cancel-btn');
  await expect(modal(page)).toHaveCount(0);
  await expect(page.locator('#review-highlights-btn')).toBeEnabled();
  expect(await sent(page)).toEqual([]);
  expect(await calls(page, 'start_local_copies')).toEqual([]);
});

test('Change… picks another folder, and one the copies cannot go to greys out Copy', async ({ page }) => {
  await review(page);
  const copy = page.locator('#local-copies-copy-btn');
  await expect(copy).toBeEnabled();
  await page.evaluate(() => { window.__picked = 'G:\\My Drive\\here'; });
  await page.click('#local-copies-change-btn');
  await expect(page.locator('#local-copies-room')).toHaveText('That folder is on Google Drive too. Pick one on this PC.');
  await expect(copy).toBeDisabled();

  await page.evaluate(() => { window.__picked = 'E:\\demo copies'; });
  await page.click('#local-copies-change-btn');
  await expect(copy).toBeEnabled();
  await copy.click();
  await expect(page.locator('#queue li').first()).toHaveText('E:\\demo copies\\carp8.6draftharryaxis.dem');
  expect(await page.evaluate(() => window.__folder())).toBe('E:\\demo copies');
});

test('while the folder window is open nothing can be answered', async ({ page }) => {
  await review(page);
  await expect(page.locator('#local-copies-copy-btn')).toBeEnabled();
  await page.evaluate(() => { window.__picked = new Promise((resolve) => { window.__pick = resolve; }); });
  await page.click('#local-copies-change-btn');
  for (const id of ['copy', 'play', 'cancel', 'change']) await expect(page.locator(`#local-copies-${id}-btn`)).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(modal(page)).toBeVisible();
  await page.evaluate(() => window.__pick(null));
  for (const id of ['copy', 'play', 'cancel', 'change']) await expect(page.locator(`#local-copies-${id}-btn`)).toBeEnabled();
  await expect(page.locator('#local-copies-folder')).toHaveText('C:\\Games\\Half-Life\\dod');
  await expect(page.locator('#local-copies-change-btn')).toBeFocused();
});

test('Cancel during the copy asks the backend to stop, once', async ({ page }) => {
  await page.addInitScript(() => { window.__copyHold = new Promise((resolve) => { window.__copyDone = resolve; }); });
  await review(page);
  await page.click('#local-copies-copy-btn');
  await page.click('#local-copies-cancel-btn');
  await expect(page.locator('#local-copies-cancel-btn')).toBeDisabled();
  await expect(page.locator('#local-copies-status')).toHaveText('Stopping…');
  expect(await calls(page, 'cancel_local_copies')).toHaveLength(1);
  await page.evaluate(() => window.__copyDone());
  await expect(modal(page)).toHaveCount(0);
});
