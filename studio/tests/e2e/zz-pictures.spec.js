// Temporary: pictures of the sidebar for the draft's review, printed into the job's log.
import { test } from './fixtures.js';
import { bootClips } from './new-clips-page-data.js';

test('pictures of the sidebar', async ({ page }) => {
  for (const [width, height, name] of [[1440, 900, 'sidebar'], [800, 600, 'sidebar-smallest'], [1440, 600, 'sidebar-low']]) {
    await page.setViewportSize({ width, height });
    if (name === 'sidebar') await bootClips(page);
    await page.waitForTimeout(400);
    const lines = (await page.screenshot({ type: 'jpeg', quality: 85 })).toString('base64').match(/.{1,8000}/g);
    lines.forEach((part, i) => console.log(`SHOT ${name} ${i} ${lines.length} ${part}`));
  }
});
