// Prints pictures of Likely Keeps to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootList, makeList } from './new-demos-list-data.js';
import { makeKinds, makeSavedMarks } from './likely-keeps-data.js';

test.use({ deviceScaleFactor: 2 });
const SHOTS = { day: [1440, false, {}], fresh: [1440, true, {}], marks: [1440, true, makeSavedMarks()], small: [800, true, makeSavedMarks()] };
for (const [name, [width, change, saved]] of Object.entries(SHOTS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await bootList(page, { demos: [...makeKinds(), ...makeList().filter((d) => !d.missing && !d.damage).map((d) => ({ ...d, file_key: `x${d.file_key}` }))] });
    await page.evaluate((library) => { window.__mockInvokeHandlers.review_library_all = () => library; }, saved);
    await page.getByRole('button', { name: 'Review options' }).click();
    await page.locator('#review-covers-select').selectOption({ label: 'Likely Keeps' });
    if (change) await page.locator('.demos-likely-toggle').click();
    await page.waitForTimeout(600);
    const text = (await page.screenshot({ type: 'jpeg', quality: 82, clip: { x: 0, y: 0, width: Math.min(width, 800), height: 900 } })).toString('base64');
    const parts = text.match(/.{1,6000}/g);
    parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
  });
}
