// TEMPORARY, dropped before the review ends: prints pictures of the text box
// menu to the job log as SHOT lines.
import { test, waitForBoot } from './fixtures.js';

async function shot(page, name, clip) {
  const jpeg = (await page.screenshot({ type: 'jpeg', quality: 80, clip })).toString('base64');
  const parts = jpeg.match(/.{1,3000}/g);
  parts.forEach((part, i) => console.log(`SHOT ${name} ${i + 1}/${parts.length} ${part}`));
}

for (const newUi of [false, true]) {
  test(`pictures ${newUi ? 'new' : 'today'}`, async ({ page }) => {
    await page.setViewportSize({ width: 1100, height: 700 });
    await page.addInitScript((on) => {
      window.__mockInvokeHandlers = {
        get_settings: () => ({ setup_dismissed: true, new_ui: on }),
        hook_dll_override_allowed: () => true,
      };
    }, newUi);
    await page.goto('/index.html');
    await waitForBoot(page);
    const box = page.locator('#demo-search-input');
    await box.fill('avalanche');
    await box.selectText();
    await box.click({ button: 'right' });
    await page.locator('.context-menu').waitFor();
    await shot(page, newUi ? 'new-text' : 'today-text');
  });
}
