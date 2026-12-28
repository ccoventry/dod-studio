// The new look's windows (pop_ups.css, pop_ups.js), each opened in the real app shell:
// they fit a big and the smallest window, share one box and one filled button, and are
// today's again with the look off.
import { test, expect } from './fixtures.js';
import { bootPopUps, openPopUp, POP_UPS, showMessages } from './new-pop-ups-data.js';

const names = Object.keys(POP_UPS);
const bootFor = (page, name, more = {}) => bootPopUps(page, { ...POP_UPS[name][2], ...more });

/** What of a window's buttons, boxes to type in and words sits outside the room its box
 * leaves them, and whether the box itself sits outside Studio's window. */
const misfits = (popUp) => popUp.evaluate((modal) => {
  const content = modal.querySelector('.modal-content');
  const box = content.getBoundingClientRect();
  const { paddingLeft, paddingRight } = getComputedStyle(content);
  const left = box.left + parseFloat(paddingLeft);
  const right = box.right - parseFloat(paddingRight);
  const found = [];
  if (box.left < 0 || box.top < 0 || box.right > innerWidth || box.bottom > innerHeight) found.push(`the box, ${[box.left, box.top, box.right, box.bottom].map(Math.round)}`);
  if (content.scrollWidth > content.clientWidth) found.push(`the box scrolls sideways, ${content.scrollWidth} in ${content.clientWidth}`);
  for (const el of content.querySelectorAll('button, input, select, textarea, h2, p')) {
    const at = el.getBoundingClientRect();
    if (at.width && (at.left < left - 1 || at.right > right + 1)) found.push(`${el.tagName} ${el.id || el.textContent.trim()}`);
    if (el.tagName === 'BUTTON' && el.scrollWidth > el.clientWidth) found.push(`the words of ${el.id || el.textContent.trim()}`);
  }
  return found;
});

for (const [width, height] of [[1440, 900], [800, 600]]) {
  for (const name of names) {
    test(`${name} fits a ${width} by ${height} window`, async ({ page }) => {
      await page.setViewportSize({ width, height });
      await bootFor(page, name);
      const popUp = await openPopUp(page, name);
      expect(await misfits(popUp)).toEqual([]);
      // One look for all of them, and one answer that stands out.
      await expect(popUp.locator('.modal-content')).toHaveCSS('border-radius', '16px');
      expect(await popUp.locator('button.primary-btn:visible').count()).toBeLessThanOrEqual(1);
    });
  }
}

test('with the new look off a window is drawn and worded as today, also after switching it off', async ({ page }) => {
  await bootFor(page, 'gameOpen', { on: false });
  const popUp = await openPopUp(page, 'gameOpen');
  const title = popUp.locator('h2');
  const today = async () => {
    await expect(popUp.locator('.modal-content')).toHaveCSS('border-radius', '0px');
    await expect(title).toHaveText('Day of Defeat Is Already Running');
    await expect(popUp.locator('#process-modal-force-relaunch-btn')).toHaveText('Force Relaunch');
  };
  await today();
  const flip = () => page.evaluate(() => document.querySelector('#config-new-ui').click());
  await flip();
  await expect(title).toHaveText('The game is already open');
  await expect(popUp.locator('.modal-content')).toHaveCSS('border-radius', '16px');
  await flip();
  await today();
});

test('the window about an open game keeps its own words each time it opens', async ({ page }) => {
  await bootFor(page, 'gameOpen');
  const popUp = await openPopUp(page, 'gameOpen');
  const words = popUp.locator('#process-modal-body');
  await expect(words).toContainText("this batch can't run in it");
  await popUp.locator('#process-modal-cancel-btn').click();
  await expect(popUp).toBeHidden();
  await page.evaluate(async () => (await import('/src/detail_pane.js')).requestProcessGuardedLaunch(() => {}));
  await expect(words).toContainText('starting the game a second time');
  await expect(popUp.locator('h2')).toHaveText('The game is already open');
});

test('OBS left recording is asked in a window of the app’s own, and its answer stops OBS', async ({ page }) => {
  await bootFor(page, 'obsRecording');
  const popUp = await openPopUp(page, 'obsRecording');
  await expect(popUp.locator('h2')).toHaveText('OBS is still recording');
  await page.evaluate(() => { window.__mockInvokeHandlers.obs_recover_orphan = () => 'D:/captures/session_1/take0004/clip.mkv'; });
  await popUp.getByRole('button', { name: 'Stop and keep' }).click();
  await expect.poll(() => page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'obs_recover_orphan').length)).toBe(1);
});

test('messages in the corner are dark cards, their buttons inside them', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await bootPopUps(page);
  await showMessages(page);
  const messages = page.locator('#toast-container .toast');
  await expect(messages).toHaveCount(4);
  const backgrounds = await messages.evaluateAll((all) => [...new Set(all.map((m) => getComputedStyle(m).backgroundColor))]);
  expect(backgrounds).toHaveLength(1);
  const outside = await messages.evaluateAll((all) => all.flatMap((m) => {
    const card = m.getBoundingClientRect();
    return [...m.querySelectorAll('button')].filter((b) => b.getBoundingClientRect().right > card.right).map((b) => b.textContent);
  }));
  expect(outside).toEqual([]);
});
