// TEMPORARY, dropped before the review ends: prints a picture of the file menu
// to the job log as SHOT lines.
import { test } from './fixtures.js';
import { bootClips } from './new-clips-page-data.js';

async function shot(page, name) {
  const jpeg = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
  const parts = jpeg.match(/.{1,3000}/g);
  parts.forEach((part, i) => console.log(`SHOT ${name} ${i + 1}/${parts.length} ${part}`));
}

test('picture of the file menu', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 860 });
  await bootClips(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.take_capture_states = ({ takeFolders }) => takeFolders.map(() => ({
      exists: true,
      renders: [{ started_unix_ms: 1_700_100_100_000, stream: 'all', codec: 'prores', fps: 60, outcome: 'finished', output_path: 'F:/clips/avalanche_06_6k_thompson.mov', output_exists: true, output_size_bytes: 800_000_000 }],
    }));
  });
  await page.locator('.clip-open').first().click();
  const render = page.locator('.capture-history-render').first();
  await render.waitFor();
  await render.click({ button: 'right', position: { x: 30, y: 6 } });
  await page.locator('.context-menu-item').first().hover();
  await shot(page, 'file-menu');
});
