// Prints pictures of the new Demos list to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootList, NAMES } from './new-demos-list-data.js';

const row = (page, name) => page.locator('#master-demo-table-body .demo-card').filter({ hasText: name });
const SHOTS = {
  normal: [1440, 900, async (page) => {
    await row(page, NAMES.AVALANCHE).getByRole('checkbox').check();
    await row(page, NAMES.LONG).getByRole('checkbox').check();
  }],
  narrow: [1000, 700],
  small: [800, 600],
  filters: [1440, 900, async (page) => {
    await page.locator('.demos-filters-btn').click();
    await page.locator('.demos-panel .demos-chip').filter({ hasText: 'Multi-kill' }).click();
    await page.getByRole('button', { name: 'Review options' }).click();
  }],
  grouped: [1440, 900, async (page) => {
    await page.locator('#master-group-by-select').selectOption({ label: 'Map' });
    await page.getByRole('button', { name: '+ Add demos' }).click();
  }],
  menu: [1440, 900, async (page) => { await row(page, NAMES.LONG).locator('.demo-card-menu').click(); }],
  empty: [1440, 900, null, []],
};
for (const [name, [width, height, set, demos]] of Object.entries(SHOTS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootList(page, demos ? { demos } : {});
    if (!demos) await row(page, NAMES.AVALANCHE).locator('.demo-card-file').click();
    await set?.(page);
    await page.locator('#toast-container').evaluate((n) => n.replaceChildren()).catch(() => {});
    await page.waitForTimeout(600);
    const text = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
    const parts = text.match(/.{1,6000}/g);
    parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
  });
}
