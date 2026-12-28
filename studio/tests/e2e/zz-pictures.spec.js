// Prints pictures of the new Clips page to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootClips, job } from './new-clips-page-data.js';

const JOBS = [
  job(1, { status: 'Finished', progress: 100, output_path: 'E:/clips/avalanche_opening_6k.mov', output_size_bytes: 900_000_000 }),
  job(2, { status: 'Rendering', progress: 45, speed: '1.4x' }),
  job(3), job(5, { status: 'Error', error_log: 'x' }),
];

const SHOTS = {
  normal: [1440, 900, async () => {}],
  menu: [1440, 900, (page) => page.locator('.clips-run-more').click()],
  quiet: [1440, 900, async () => {}],
  narrow: [1000, 700, async () => {}],
  opened: [1440, 900, (page) => page.locator('.clip-open').nth(2).click()],
  rowmenu: [1440, 900, (page) => page.locator('.clip-item').first().locator('.clip-more').click()],
  small: [800, 600, async () => {}],
};
for (const [name, [width, height, act]] of Object.entries(SHOTS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootClips(page, { jobs: name !== 'normal' && name !== 'small' ? [] : JOBS });
    // As a fresh install has it.
    await page.locator('#config-finish-clips').evaluate((box) => { box.value = 'finish'; box.dispatchEvent(new Event('change', { bubbles: true })); });
    await page.locator('.clip-tick').nth(3).check();
    await page.locator('.clip-tick').nth(4).check();
    await act(page);
    await page.evaluate(() => { document.querySelector('#toast-container')?.replaceChildren(); });
    await page.locator('.clips-table').evaluate((node) => node.scrollTo(0, 0));
    await page.waitForTimeout(600);
    const text = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
    const parts = text.match(/.{1,6000}/g);
    parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
  });
}
