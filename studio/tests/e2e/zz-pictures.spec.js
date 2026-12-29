// Temporary: pictures of the green buttons for the draft's review, printed into the job's log.
import { test } from './fixtures.js';
import { bootClips } from './new-clips-page-data.js';
import { bootSide } from './new-highlights-side-data.js';
import { bootNewLook } from './new-settings-pages-data.js';
import { bootPopUps, openPopUp } from './new-pop-ups-data.js';

const shoot = async (page, name) => {
  await page.waitForTimeout(500);
  const lines = (await page.screenshot({ type: 'jpeg', quality: 88 })).toString('base64').match(/.{1,8000}/g);
  lines.forEach((part, i) => console.log(`SHOT ${name} ${i} ${lines.length} ${part}`));
};
const line = (page, id) => page.locator(`.shell-item[data-page="${id}"]`);
const quiet = (page) => page.evaluate(() => document.querySelector('#toast-container')?.remove());

test('pictures: Demos', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootSide(page);
  await quiet(page);
  await shoot(page, 'demos');
  await page.locator('#review-highlights-btn').hover();
  await shoot(page, 'demos-hover');
  await page.keyboard.press('Shift');
  await page.locator('#review-highlights-btn').focus();
  await shoot(page, 'demos-focus');
});

test('pictures: Clips', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootClips(page);
  await quiet(page);
  await shoot(page, 'clips');
});

test('pictures: Settings and tools', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootNewLook(page, { demos: 3 });
  for (const id of ['settings', 'hd-textures', 'auditor', 'blender']) {
    await line(page, id).click();
    await quiet(page);
    await shoot(page, id);
  }
  await page.evaluate(() => document.querySelector('#setup-menu-btn').click());
  await shoot(page, 'setup');
});

test('pictures: disabled, the banner and a ring', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootNewLook(page, { demos: 3 });
  await line(page, 'hd-textures').click();
  await quiet(page);
  await page.keyboard.press('Shift');
  await page.locator('.primary-btn:visible').first().focus();
  await shoot(page, 'ring-hd');
  await line(page, 'blender').click();
  // The Analyzer's banner on this page: only its colours are looked at.
  await page.evaluate(() => {
    const banner = document.createElement('div');
    banner.className = 'analyzer-warning-banner';
    banner.innerHTML = '4 minutes of this demo are damaged. <button class="analyzer-damage-repair primary-btn">Repair now</button> <button class="analyzer-damage-repair-split primary-btn">Repair &amp; Split</button>';
    document.querySelector('#pane-blender').prepend(banner);
  });
  await shoot(page, 'banner');
});

test('pictures: the report and the update', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootPopUps(page);
  await openPopUp(page, 'report');
  await quiet(page);
  await shoot(page, 'popup-report');
  await page.evaluate(() => { document.querySelector('#report-modal').style.display = 'none'; });
  await openPopUp(page, 'update');
  await page.evaluate(() => { document.querySelector('#download-install-update-btn').style.display = ''; });
  await shoot(page, 'popup-update');
});

test('pictures: pop-ups', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootPopUps(page);
  await openPopUp(page, 'unsaved');
  await quiet(page);
  await shoot(page, 'popup-unsaved');
});

test('pictures: a pop-up with a list', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await bootPopUps(page);
  await openPopUp(page, 'movedDemos');
  await quiet(page);
  await shoot(page, 'popup-moved');
});
