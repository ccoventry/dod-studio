// Temporary: pictures of an open clip and its takes for the review of the draft, printed into the job log.
import { test } from './fixtures.js';
import { bootClips, job, sendJobs, makeDemos, makeOlderTakes, makeProject } from './new-clips-page-data.js';

const shoot = async (page, name) => {
  await page.waitForTimeout(500);
  const lines = (await page.screenshot({ type: 'jpeg', quality: 88 })).toString('base64').match(/.{1,8000}/g);
  lines.forEach((part, i) => console.log(`SHOT ${name} ${i} ${lines.length} ${part}`));
};

for (const [width, height] of [[1440, 900], [800, 600]]) {
  test(`pictures: a clip with older takes, ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootClips(page, {
      project: makeProject(makeDemos(), makeOlderTakes()), gone: ['H:/captures/session_0/take0001', 'E:/clips/anzio_5k_lost.mov'],
    });
    await sendJobs(page, [job(7, { take_key: 'session_0/take0007', take_folder: 'H:/captures/session_0/take0007', status: 'Finished' })]);
    await page.evaluate(() => document.querySelector('#toast-container')?.remove());
    await page.locator('.clip-item').filter({ hasText: '· 13:02' }).locator('.clip-kills').click();
    await page.locator('.clip-takes-table').scrollIntoViewIfNeeded();
    await page.locator('.clips-title').hover();
    await shoot(page, `older-closed-${width}`);
    await page.locator('.clip-takes-toggle').click();
    await page.locator('.clip-takes-table').scrollIntoViewIfNeeded();
    await page.locator('.clips-title').hover();
    await shoot(page, `older-open-${width}`);
    await page.locator('.clip-item').filter({ hasText: 'avalanche_opening_6k' }).locator('.clip-kills').click();
    await page.locator('.clip-takes-table').scrollIntoViewIfNeeded();
    await page.locator('.clips-title').hover();
    await shoot(page, `one-take-${width}`);
  });
}
