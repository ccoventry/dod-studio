// TEMPORARY, dropped before the review ends: prints pictures of the highlight menu
// to the job log as SHOT lines.
import { test } from './fixtures.js';
import { NAMES, bootSide } from './new-highlights-side-data.js';

async function shot(page, name) {
  const jpeg = (await page.screenshot({ type: 'jpeg', quality: 85 })).toString('base64');
  const parts = jpeg.match(/.{1,3000}/g);
  parts.forEach((part, i) => console.log(`SHOT ${name} ${i + 1}/${parts.length} ${part}`));
}

const line = (page, n) => page.locator('#detail-streaks-list .highlights-item').nth(n).locator('.highlights-words');

for (const [name, demo, n, width] of [['clip', NAMES.AVALANCHE, 1, 1440], ['unmarked', NAMES.AVALANCHE, 4, 1440], ['hltv', NAMES.HLTV, 1, 1000]]) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 820 });
    await bootSide(page, { name: demo });
    await page.waitForTimeout(300);
    await line(page, n).click({ button: 'right' });
    await page.locator('.context-menu-item').nth(1).hover();
    await shot(page, name);
  });
}
