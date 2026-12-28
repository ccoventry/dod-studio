// Temporary: pictures of the page for the draft's review, printed into the job's log.
import { test } from './fixtures.js';
import { bootList, makeList } from './new-demos-list-data.js';
import { bootSide } from './new-highlights-side-data.js';

async function shot(page, name) {
  await page.waitForTimeout(400);
  const data = (await page.screenshot({ type: 'jpeg', quality: 82 })).toString('base64');
  const lines = data.match(/.{1,8000}/g);
  lines.forEach((part, i) => console.log(`SHOT ${name} ${i} ${lines.length} ${part}`));
}

test('pictures', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootSide(page);
  await page.locator('.highlights-item').nth(1).getByRole('button', { name: 'Captured' }).click();
  await shot(page, 'clips-from-demos');
});

test('pictures of the filters', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootList(page, { demos: makeList() });
  await page.locator('.demo-card-file').first().click();
  await page.locator('.demos-filters-btn').click();
  for (const name of ['Multi-kill', 'Has my work']) await page.locator('.demos-panel').getByRole('checkbox', { name }).check();
  await shot(page, 'filters-open');
  await page.setViewportSize({ width: 800, height: 600 });
  await shot(page, 'filters-smallest');
  await page.locator('.demos-done').click();
  await page.setViewportSize({ width: 1440, height: 900 });
  await shot(page, 'filters-closed');
});
