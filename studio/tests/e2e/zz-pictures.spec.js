// Temporary: pictures of the sidebar for the draft's review, printed into the job's log.
import { test } from './fixtures.js';
import { bootSide } from './new-highlights-side-data.js';

const shoot = async (page, name) => {
  await page.waitForTimeout(500);
  const lines = (await page.screenshot({ type: 'jpeg', quality: 88 })).toString('base64').match(/.{1,8000}/g);
  lines.forEach((part, i) => console.log(`SHOT ${name} ${i} ${lines.length} ${part}`));
};

test('pictures: the sidebar, open and collapsed', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootSide(page);
  await page.evaluate(() => document.querySelector('#toast-container')?.remove());
  await shoot(page, 'sidebar-open');
  await page.locator('[data-action="sidebar-width"]').click();
  await shoot(page, 'sidebar-collapsed');
});
