// Prints pictures of the new look's windows to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootPopUps, openPopUp, POP_UPS, showMessages } from './new-pop-ups-data.js';

async function shoot(page, name) {
  await page.waitForTimeout(500);
  const text = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
  const parts = text.match(/.{1,6000}/g);
  parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
}
for (const name of Object.keys(POP_UPS)) {
  test(`picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width: 1200, height: 750 });
    await bootPopUps(page, POP_UPS[name][2]);
    await openPopUp(page, name);
    await shoot(page, name);
  });
}
for (const name of ['question', 'report', 'findByPlayer', 'needsAttention']) {
  test(`small picture ${name}`, async ({ page }) => {
    await page.setViewportSize({ width: 800, height: 600 });
    await bootPopUps(page, POP_UPS[name][2]);
    await openPopUp(page, name);
    await shoot(page, `${name}-small`);
  });
}
test('today question', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 750 });
  await bootPopUps(page, { on: false });
  await openPopUp(page, 'question');
  await shoot(page, 'question-today');
});
test('picture messages', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 750 });
  await bootPopUps(page);
  await showMessages(page);
  await page.evaluate(() => document.querySelector('#master-demo-table-body tr:nth-child(2) td:nth-child(2)').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 420, clientY: 260 })));
  await shoot(page, 'messages');
});
