// Temporary: pictures of a clip with three takes for the draft's review, printed into the job's log.
import { test } from './fixtures.js';
import { bootClips, job, sendJobs, makeDemos, makeOlderTakes, makeProject } from './new-clips-page-data.js';

const shoot = async (page, name) => {
  await page.waitForTimeout(500);
  const lines = (await page.screenshot({ type: 'jpeg', quality: 88 })).toString('base64').match(/.{1,8000}/g);
  lines.forEach((part, i) => console.log(`SHOT ${name} ${i} ${lines.length} ${part}`));
};

for (const [width, height] of [[1440, 900], [1200, 800], [800, 600]]) {
  test(`pictures: a clip with three takes, ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootClips(page, {
      project: makeProject(makeDemos(), makeOlderTakes()), gone: ['H:/captures/session_0/take0001', 'E:/clips/anzio_5k_lost.mov'],
    });
    await page.evaluate(() => document.querySelector('#toast-container')?.remove());
    await page.locator('.clips-title').hover();
    await shoot(page, `takes-closed-${width}`);
    await page.locator('.clip-item').filter({ hasText: '· 13:02' }).locator('.clip-kills').click();
    await page.locator('.clip-takes-table').scrollIntoViewIfNeeded();
    await page.locator('.clips-title').hover();
    await shoot(page, `takes-open-${width}`);
    await sendJobs(page, [job(7, { take_key: 'session_0/take0007', take_folder: 'H:/captures/session_0/take0007', status: 'Rendering', progress: 45 })]);
    await shoot(page, `takes-rendering-${width}`);
  });
}
