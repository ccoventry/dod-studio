// TEMPORARY, dropped before the review ends: prints a picture of the menu's words
// to the job log as SHOT lines.
import { test } from './fixtures.js';
import { bootList } from './new-demos-list-data.js';

test('picture of the list words', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 860 });
  await bootList(page);
  await page.locator('.demo-card-menu').first().click();
  await page.locator('.context-menu-item').last().hover();
  const jpeg = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
  const parts = jpeg.match(/.{1,3000}/g);
  parts.forEach((part, i) => console.log(`SHOT list-words ${i + 1}/${parts.length} ${part}`));
});
