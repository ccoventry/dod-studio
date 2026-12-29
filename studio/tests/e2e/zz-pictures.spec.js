// TEMPORARY, dropped before the review ends: prints pictures of the highlight menu
// to the job log as SHOT lines.
import { test } from './fixtures.js';
import { bootSide } from './new-highlights-side-data.js';

async function shot(page, name) {
  const jpeg = (await page.screenshot({ type: 'jpeg', quality: 85 })).toString('base64');
  const parts = jpeg.match(/.{1,3000}/g);
  parts.forEach((part, i) => console.log(`SHOT ${name} ${i + 1}/${parts.length} ${part}`));
}

test('pictures of Edit kill range', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 820 });
  await bootSide(page);
  const line = page.locator('#detail-streaks-list .highlights-item').nth(0);
  const rightClick = () => line.locator('.highlights-words').click({ button: 'right' });
  await rightClick();
  await page.getByRole('menuitem', { name: 'Edit kill range' }).click();
  await page.keyboard.type('2');
  await page.keyboard.press('Tab');
  await shot(page, 'range-open');
  await line.locator('.highlights-arrow').click();
  await rightClick();
  await page.getByRole('menuitem', { name: 'Edit kill range' }).hover();
  await shot(page, 'range-menu');
});
