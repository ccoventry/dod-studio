// Temporary: pictures of the calmer Clips page for the draft's review, printed into the job's log.
import { test } from './fixtures.js';
import { bootSide } from './new-highlights-side-data.js';
import { bootClips } from './new-clips-page-data.js';

const shoot = async (page, name) => {
  await page.waitForTimeout(500);
  const lines = (await page.screenshot({ type: 'jpeg', quality: 88 })).toString('base64').match(/.{1,8000}/g);
  lines.forEach((part, i) => console.log(`SHOT ${name} ${i} ${lines.length} ${part}`));
};
const quiet = (page) => page.evaluate(() => document.querySelector('#toast-container')?.remove());

for (const [width, height] of [[1440, 900], [1100, 750], [800, 600]]) {
  test(`pictures: Clips, ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootClips(page);
    await quiet(page);
    await page.locator('.clips-title').hover();
    await shoot(page, `clips-closed-${width}`);
    const row = page.locator('.clip-item').filter({ hasText: '· 13:02' });
    await row.locator('.clip-kills').hover();
    await shoot(page, `clips-hover-${width}`);
    await row.locator('.clip-kills').click();
    await shoot(page, `clips-open-${width}`);
  });
  test(`pictures: highlights, ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootSide(page);
    await quiet(page);
    await page.locator('.highlights-item').nth(1).locator('.highlights-words').hover();
    await shoot(page, `highlights-hover-${width}`);
  });
}

test('pictures: Clips filters and menus', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootClips(page);
  await quiet(page);
  await page.getByRole('button', { name: /^Filters/ }).click();
  await page.locator('.clips-filter-panel').getByLabel('Recorded by').selectOption({ label: 'Brain' });
  await shoot(page, 'clips-filters');
  await page.getByRole('button', { name: 'Export', exact: true }).click();
  await shoot(page, 'clips-export');
});
