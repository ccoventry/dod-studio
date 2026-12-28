// Prints pictures of the new look's windows to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootPopUps, fillLists, openPopUp, POP_UPS } from './new-pop-ups-data.js';

async function shoot(page, name) {
  await page.waitForTimeout(500);
  const text = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
  const parts = text.match(/.{1,6000}/g);
  parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
}
for (const name of Object.keys(POP_UPS)) {
  test(`picture ${name}`, async ({ page }) => {
for (const [name, full, width, height] of [
  ['foundByPlayer', false, 800, 600], ['foundByPlayer', true, 800, 600], ['foundByPlayer', true, 960, 600], ['foundByPlayer', true, 1200, 750],
  ['needsAttention', true, 800, 600], ['whatsNew', true, 800, 600], ['report', false, 800, 600], ['teams', true, 800, 600], ['movedDemos', true, 800, 600],
]) {
  test(`picture ${name} ${full} ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootPopUps(page, POP_UPS[name][2]);
    const popUp = await openPopUp(page, name);
    if (full) await fillLists(popUp);
    await shoot(page, `${name}-${full ? 'full' : 'few'}-${width}`);
  });
}
