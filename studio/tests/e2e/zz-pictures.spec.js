// TEMPORARY, dropped before the review ends: prints a picture of the grouped half's menu
// to the job log as SHOT lines.
import { test } from './fixtures.js';
import { bootList, makeHalf } from './new-demos-list-data.js';

async function shot(page, name) {
  const jpeg = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
  const parts = jpeg.match(/.{1,3000}/g);
  parts.forEach((part, i) => console.log(`SHOT ${name} ${i + 1}/${parts.length} ${part}`));
}

test('picture of the half\'s menu', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 860 });
  await bootList(page, { demos: makeHalf(), half: true });
  await page.locator('#queue-attention-review-btn').click();
  await page.locator('#queue-attention-rows').getByRole('button', { name: 'Group', exact: true }).click();
  await page.keyboard.press('Escape');
  const half = page.locator('.queue-group-row');
  await half.waitFor();
  await half.locator('.demo-card-menu').click();
  await page.locator('.context-menu-item').first().hover();
  await shot(page, 'half-menu');
});
