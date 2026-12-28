// Prints pictures of Setup's question to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootNewLook } from './new-settings-pages-data.js';

const FRESH = { setup_use: '', setup_dismissed: false, hl_path: '', hlae_path: '', ffmpeg_path: '', target_drives: [], render_export_dirs: [] };
const HALF = { ...FRESH, hl_path: 'D:/Games/Half-Life/hl.exe' };
const pick = (name) => (page) => page.getByRole('radio', { name, exact: true }).check();
const SHOTS = {
  'q-start': [1440, 900, HALF, () => {}],
  'q-commands': [1440, 900, HALF, pick('Just the in-game commands, I record myself')],
  'q-narrow': [1000, 700, FRESH, pick('Watching and sharing')],
  'q-small': [800, 600, FRESH, () => {}],
  'q-line': [1440, 900, { ...HALF, setup_use: 'commands', setup_closed: true }, () => {}],
  'q-row': [1440, 900, { ...HALF, setup_use: 'commands', setup_closed: true }, async (page) => {
    await page.locator('.shell-item[data-page="settings"]').click();
    await page.locator('.settings-nav-link[data-section="app"]').click();
  }],
};
for (const [name, [width, height, settings, go]] of Object.entries(SHOTS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootNewLook(page, { settings });
    await go(page);
    await page.waitForTimeout(700);
    const text = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
    const parts = text.match(/.{1,6000}/g);
    parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
  });
}
