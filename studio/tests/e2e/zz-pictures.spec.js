// Temporary: pictures of the flag tags and the tag boxes for the draft's review, printed into the job's log.
import { test, waitForBoot } from './fixtures.js';
import { bootNewLook } from './new-settings-pages-data.js';
import { bootSide, makeDemos } from './new-highlights-side-data.js';

const shoot = async (target, name) => {
  await new Promise((done) => { setTimeout(done, 500); });
  const lines = (await target.screenshot({ type: 'jpeg', quality: 90 })).toString('base64').match(/.{1,8000}/g);
  lines.forEach((part, i) => console.log(`SHOT ${name} ${i} ${lines.length} ${part}`));
};
const quiet = (page) => page.evaluate(() => document.querySelector('#toast-container')?.remove());

test('pictures: today\'s cards', async ({ page }) => {
  await page.setViewportSize({ width: 1040, height: 900 });
  await page.goto('/tests/e2e/highlight-cards.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate(() => {
    const { streaks } = window.__demos[0];
    streaks[2].flag_tags = [[], ['cap_out'], ['cap_out'], ['cap_out']];
    streaks[4].flag_tags = [['saved_last_flag'], []];
    window.__show(0);
  });
  const cards = page.locator('#detail-streaks-list .highlight-card');
  await shoot(cards.nth(2), 'card-cap-out');
  await shoot(cards.nth(4), 'card-saved-the-last-flag');
});

test('pictures: the new look\'s lines', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const demos = makeDemos();
  const [{ streaks }] = demos;
  streaks[0].flag_tags = [[], ['cap_out'], ['cap_out'], ['cap_out']];
  streaks[4].flag_tags = [['saved_last_flag'], []];
  await bootSide(page, { demos });
  await quiet(page);
  await shoot(page, 'new-look-lines');
});

for (const width of [1000, 1300, 1900]) {
  test(`pictures: the boxes, ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.goto('/index.html');
    await waitForBoot(page);
    await page.getByRole('button', { name: 'Skip setup for now' }).click();
    await page.evaluate(() => {
      document.querySelector('[data-capture-subtab="configuration"]').click();
      document.querySelector('[data-tab="tab-pipeline"]').click();
    });
    await quiet(page);
    await page.locator('#config-highlight-tags').scrollIntoViewIfNeeded();
    await shoot(page, `boxes-today-${width}`);
  });
  test(`pictures: the switches, ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await bootNewLook(page, { demos: 1 });
    await quiet(page);
    await page.locator('.shell-item[data-page="settings"]').click();
    const row = page.locator('.settings-page .page-row[data-row="highlightTags"]');
    await row.scrollIntoViewIfNeeded();
    await row.getByLabel('Pistol', { exact: true }).click();
    await shoot(page, `switches-new-look-${width}`);
  });
}
