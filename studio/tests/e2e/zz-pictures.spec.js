// Prints pictures of the new highlights side to the job's log. Not kept.
import { test } from './fixtures.js';
import { NAMES, bootSide } from './new-highlights-side-data.js';

const SHOTS = {
  normal: [1440, 900, NAMES.AVALANCHE],
  hltv: [1440, 900, NAMES.HLTV],
  narrow: [1000, 700, NAMES.AVALANCHE],
  smallest: [800, 600, NAMES.AVALANCHE],
  damaged: [1440, 900, NAMES.DAMAGED],
  usual: [1200, 760, NAMES.HLTV],
  skipped: [1440, 900, NAMES.AVALANCHE],
};
for (const [name, [width, height, demo]] of Object.entries(SHOTS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootSide(page, { name: demo });
    if (name === "skipped") await page.locator(".highlight-card").last().scrollIntoViewIfNeeded();
    if (name === 'hltv') await page.locator('.highlight-card').first().locator('.streak-status-select').focus();
    if (name === 'normal') await page.locator('.capture-history-toggle').first().click();
    await page.evaluate(() => {
      document.querySelector('#toast-container')?.replaceChildren();
      document.activeElement?.blur();
    });
    await page.waitForTimeout(600);
    const text = (await page.screenshot({ type: 'jpeg', quality: 82 })).toString('base64');
    const parts = text.match(/.{1,6000}/g);
    parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
  });
}
