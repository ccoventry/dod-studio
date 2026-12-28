// Prints pictures of the new Settings, Setup and Help pages to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootNewLook } from './new-settings-pages-data.js';

const settings = async (page, section) => {
  await page.locator('.shell-item[data-page="settings"]').click();
  if (section) await page.locator(`.settings-nav-link[data-section="${section}"]`).click();
};
const help = (page) => page.locator('.shell-item[data-page="help"]').click();
const setup = async (page, step = 0) => {
  await page.evaluate(() => document.querySelector('#setup-menu-btn').click());
  await page.locator('.setup-page-step').nth(step).click();
};
const SHOTS = {
  'settings-normal': [1440, 900, (p) => settings(p)],
  'settings-narrow': [1000, 700, (p) => settings(p)],
  'settings-small': [800, 600, (p) => settings(p)],
  'settings-files': [1440, 900, (p) => settings(p, 'files')],
  'settings-obs': [1440, 900, (p) => settings(p, 'obs'), { capture_mode: 'obs' }],
  'settings-picture': [1440, 900, (p) => settings(p, 'picture')],
  'settings-commands': [1440, 900, (p) => settings(p, 'commands')],
  'settings-render': [1440, 900, (p) => settings(p, 'render')],
  'settings-advanced': [1440, 900, (p) => settings(p, 'advanced')],
  'settings-app': [1440, 900, (p) => settings(p, 'app')],
  'settings-names': [1440, 900, (p) => settings(p, 'names')],
  'settings-wide': [1920, 1000, (p) => settings(p, 'length')],
  'help-normal': [1440, 900, help],
  'help-small': [800, 600, help],
  'setup-normal': [1440, 900, (p) => setup(p, 1)],
  'setup-first': [1440, 900, (p) => setup(p, 0)],
  'setup-narrow': [1000, 700, (p) => setup(p, 3)],
  'setup-small': [800, 600, (p) => setup(p, 1)],
};
for (const [name, [width, height, go, own]] of Object.entries(SHOTS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootNewLook(page, { settings: own, demos: 3 });
    await go(page);
    await page.waitForTimeout(700);
    await page.evaluate(() => document.querySelectorAll('.toast, #toast-container > *').forEach((t) => t.remove()));
    const text = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
    const parts = text.match(/.{1,6000}/g);
    parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
  });
}
