// Prints pictures of the new Demos list to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootList, makeList } from './new-demos-list-data.js';

const SHOTS = {
  normal: [1440, 900, null],
  bymap: [1440, 900, 'Map'],
  narrow: [800, 600, null],
  narrowmap: [800, 600, 'Map'],
};
for (const [name, [width, height, group]] of Object.entries(SHOTS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootList(page, { demos: makeList() });
    await page.evaluate(() => { document.querySelector('.demos-scan-close').click(); });
    if (group) await page.locator('#master-group-by-select').selectOption({ label: group });
    await page.evaluate(() => document.querySelector('#toast-container')?.replaceChildren());
    if (height < 700) await page.locator('#master-demo-table-body .demo-card').nth(1).scrollIntoViewIfNeeded();
    await page.waitForTimeout(600);
    const text = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
    const parts = text.match(/.{1,6000}/g);
    parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
  });
}
