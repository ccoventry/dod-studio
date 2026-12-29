// TEMPORARY, dropped before the review ends: prints a picture of the group heading's menu
// to the job log as SHOT lines.
import { test } from './fixtures.js';
import { bootList } from './new-demos-list-data.js';

async function shot(page, name) {
  const jpeg = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
  const parts = jpeg.match(/.{1,3000}/g);
  parts.forEach((part, i) => console.log(`SHOT ${name} ${i + 1}/${parts.length} ${part}`));
}

test('picture of the heading menu', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 860 });
  await bootList(page);
  await page.locator('#master-group-by-select').selectOption({ label: 'Map' });
  const heading = page.locator('#master-demo-table .queue-match-header').first();
  await heading.waitFor();
  await heading.click({ button: 'right', position: { x: 120, y: 14 } });
  await page.locator('.context-menu-item').first().hover();
  await shot(page, 'heading-menu');
});
