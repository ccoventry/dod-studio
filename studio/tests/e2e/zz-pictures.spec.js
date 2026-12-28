// Temporary: pictures of the page for the draft's review, printed into the job's log.
import { test } from './fixtures.js';
import { bootList, makeList } from './new-demos-list-data.js';
import { NAMES, bootSide, openDemo } from './new-highlights-side-data.js';

async function shot(page, name) {
  await page.waitForTimeout(400);
  const data = (await page.screenshot({ type: 'jpeg', quality: 82 })).toString('base64');
  const lines = data.match(/.{1,8000}/g);
  lines.forEach((part, i) => console.log(`SHOT ${name} ${i} ${lines.length} ${part}`));
}
const line = (page, n) => page.locator('.highlights-item').nth(n);

test('pictures', async ({ page }) => {
  test.setTimeout(120_000);
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootSide(page);
  await page.mouse.move(700, 5);
  await shot(page, 'demos-normal');
  await line(page, 3).locator('.highlights-arrow').click();
  await line(page, 3).locator('.kr-start-input').fill('2');
  await line(page, 3).locator('.kr-start-input').press('Tab');
  await shot(page, 'demos-open-line');
  await line(page, 3).locator('.highlights-arrow').click();
  await page.locator('.highlights-more').click();
  await shot(page, 'demos-menu');
  await page.keyboard.press('Escape');
  await openDemo(page, NAMES.HLTV);
  await shot(page, 'demos-hltv');
  await openDemo(page, NAMES.AVALANCHE);
  for (const [w, h, name] of [[1920, 1080, 'wide'], [1000, 700, 'narrow'], [800, 600, 'smallest']]) {
    await page.setViewportSize({ width: w, height: h });
    await page.evaluate(() => document.querySelector('#detail-pane').scrollIntoView());
    await shot(page, `demos-${name}`);
  }
  await page.setViewportSize({ width: 1440, height: 900 });
  await line(page, 1).getByRole('button', { name: 'Captured' }).click();
  await shot(page, 'clips-from-demos');
});

test('pictures of the list', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootList(page, { demos: makeList() });
  await page.locator('.demo-card-file').first().click();
  await shot(page, 'list-normal');
  await page.getByRole('button', { name: 'Review options' }).click();
  await shot(page, 'list-review-options');
});
