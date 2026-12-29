// Temporary: pictures of the bars for the draft's review, printed into the job's log.
import { test } from './fixtures.js';
import { bootNewLook } from './new-settings-pages-data.js';
import { bootPopUps, openPopUp } from './new-pop-ups-data.js';

const shoot = async (page, name) => {
  const lines = (await page.screenshot({ type: 'jpeg', quality: 88 })).toString('base64').match(/.{1,8000}/g);
  lines.forEach((part, i) => console.log(`SHOT ${name} ${i} ${lines.length} ${part}`));
};
const quiet = (page) => page.evaluate(() => document.querySelector('#toast-container')?.remove());

test('pictures: bars', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootNewLook(page, { demos: 3 });
  await page.locator('.shell-item[data-page="auditor"]').click();
  await quiet(page);
  await page.evaluate(() => {
    const bar = document.querySelector('#audit-progress');
    bar.hidden = false;
    bar.firstElementChild.style.width = '40%';
    bar.insertAdjacentHTML('afterend', '<p><span class="spinner"></span> <progress id="a" max="1" value="0.6"></progress> <progress id="b"></progress></p>');
  });
  await page.waitForTimeout(600);
  await shoot(page, 'bar-auditor');
});

test('pictures: a sliding bar in the update window', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootPopUps(page);
  await openPopUp(page, 'update');
  await quiet(page);
  await page.evaluate(() => document.querySelector('#update-progress-bar').removeAttribute('value'));
  await page.waitForTimeout(600);
  await shoot(page, 'bar-update');
});
