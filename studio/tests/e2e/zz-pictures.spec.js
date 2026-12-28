// Prints pictures of the new Demos list to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootList, makeList } from './new-demos-list-data.js';

const SHOTS = {
  review: [1440, 900, false],
  longnormal: [1440, 900, true],
  longsmall: [800, 600, true],
};
for (const [name, [width, height, long]] of Object.entries(SHOTS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootList(page, { demos: makeList().filter((d) => !d.missing) });
    await page.evaluate(() => { document.querySelector('.demos-scan-close').click(); });
    await page.getByRole('button', { name: 'Review options' }).click();
    await page.locator('#review-covers-select').selectOption('keep');
    await page.locator('#review-hltv-select').selectOption({ label: 'Everyone' });
    if (long) {
      await page.evaluate(() => {
        document.querySelector('#review-highlights-btn').textContent = 'Review 46683 highlights';
        document.querySelector('.demos-tick-words span').textContent = '120 of 582 ticked, 100 hidden';
      });
    }
    await page.evaluate(() => document.querySelector('#toast-container')?.replaceChildren());
    await page.waitForTimeout(600);
    const text = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
    const parts = text.match(/.{1,6000}/g);
    parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
  });
}
