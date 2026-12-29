// Prints pictures of the Clips page's question to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootClips } from './new-clips-page-data.js';

const missing = { setup_use: 'commands', setup_closed: true, target_drives: [], hlae_path: '', finish_clips_after_batch: true };
const SHOTS = { 'needs-normal': [1440, 900, false], 'needs-narrow': [800, 600, false], 'needs-one-done': [1440, 900, true] };
for (const [name, [width, height, pick]] of Object.entries(SHOTS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootClips(page, { settings: missing, exportDir: '' });
    await page.locator('.clips-run-btn').click();
    if (pick) {
      await page.evaluate(() => { window.__mockInvokeHandlers['plugin:dialog|open'] = () => 'C:/HLAE/HLAE.exe'; });
      await page.locator('[data-need="hlae"] button').first().click();
    }
    await page.waitForTimeout(700);
    const text = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
    const parts = text.match(/.{1,6000}/g);
    parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
  });
}
