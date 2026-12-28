// Prints pictures of the Settings page's long rows to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootNewLook } from './new-settings-pages-data.js';

const folders = ['D:/dodstudio-captures/season-14/playoffs/raw-takes-here', 'E:/captures'];
const own = { target_drives: folders, render_export_dirs: [folders[0]], clip_name_template: '{date}_{map}_{player}_{kills}k_{weapon}_{n}' };
const SHOTS = { 'l-1440': [1440, 'files'], 'l-1200': [1200, 'files'], 'l-1000': [1000, 'files'], 'l-800': [800, 'files'], 'g-1000': [1000, 'game'], 'n-1000': [1000, 'names'], 't-1000': [1000, 'length'] };
for (const [name, [width, section]] of Object.entries(SHOTS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await bootNewLook(page, { settings: own });
    await page.locator('.shell-item[data-page="settings"]').click();
    await page.locator(`.settings-nav-link[data-section="${section}"]`).click();
    await page.waitForTimeout(700);
    const text = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
    const parts = text.match(/.{1,6000}/g);
    parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
  });
}
