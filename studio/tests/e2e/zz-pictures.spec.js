// Temporary: pictures of greyed out buttons for the draft's review, printed into the job's log.
import { test } from './fixtures.js';
import { bootNewLook } from './new-settings-pages-data.js';
import { bootSide } from './new-highlights-side-data.js';
import { bootClips } from './new-clips-page-data.js';
import { bootPopUps, openPopUp } from './new-pop-ups-data.js';

const shoot = async (page, name) => {
  await page.waitForTimeout(500);
  const lines = (await page.screenshot({ type: 'jpeg', quality: 88 })).toString('base64').match(/.{1,8000}/g);
  lines.forEach((part, i) => console.log(`SHOT ${name} ${i} ${lines.length} ${part}`));
};
const quiet = (page) => page.evaluate(() => document.querySelector('#toast-container')?.remove());

test('pictures: Auditor', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootNewLook(page, { demos: 3 });
  await page.locator('.shell-item[data-page="auditor"]').click();
  await quiet(page);
  await shoot(page, 'grey-auditor');
  await page.evaluate(() => {
    const banner = document.createElement('div');
    banner.className = 'analyzer-warning-banner';
    banner.innerHTML = '4 minutes of this demo are damaged. <button class="primary-btn" disabled>Split now</button> <button class="primary-btn">Repair now</button>';
    document.querySelector('#run-audit-btn').closest('.egui-panel').prepend(banner);
  });
  await shoot(page, 'grey-banner');
});

test('pictures: Review with nothing to play', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootSide(page);
  await page.getByRole('button', { name: 'Review options' }).click();
  await page.locator('#review-covers-select').selectOption('ticked');
  await page.getByRole('button', { name: 'Review options' }).click();
  await quiet(page);
  await shoot(page, 'grey-review');
});

test('pictures: Clips with nothing ticked', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootClips(page);
  await page.getByRole('button', { name: 'Untick all' }).click();
  await quiet(page);
  await shoot(page, 'grey-clips');
});

test('pictures: Report', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootPopUps(page);
  await openPopUp(page, 'report');
  await quiet(page);
  await shoot(page, 'grey-report');
});
