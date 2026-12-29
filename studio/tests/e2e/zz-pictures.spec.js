// Prints pictures of the new look's windows to the job's log. Not kept.
import { test } from './fixtures.js';
import { bootPopUps, openPopUp, POP_UPS } from './new-pop-ups-data.js';

test.use({ launchOptions: { ignoreDefaultArgs: ['--hide-scrollbars'] } });

async function shoot(page, name) {
  await page.waitForTimeout(500);
  const text = (await page.screenshot({ type: 'jpeg', quality: 82 })).toString('base64');
  const parts = text.match(/.{1,6000}/g);
  parts.forEach((part, i) => console.log(`SHOT ${name} ${i} ${parts.length} ${part} END`));
}
/** The start-up's own message goes, unless it is what the picture is of. */
const clear = (page) => page.evaluate(() => document.querySelector('#toast-container')?.replaceChildren());

for (const [name, on, width, height] of [
  ['question', false, 1200, 750], ['question', true, 1200, 750], ['obsRecording', true, 1200, 750], ['gameOpen', true, 1200, 750], ['unsaved', true, 1200, 750],
  ['needsAttention', true, 1200, 750], ['foundByPlayer', true, 1200, 750], ['teams', true, 1200, 750], ['report', true, 1200, 750],
  ['whatsNew', true, 1200, 750], ['combine', true, 1200, 750], ['foundByPlayer', true, 800, 600],
]) {
  test(`picture ${name} ${on} ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await bootPopUps(page, { ...POP_UPS[name][2], on });
    await openPopUp(page, name);
    await clear(page);
    await shoot(page, `${name}-${on ? 'new' : 'today'}-${width}`);
  });
}

test('picture messages', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 750 });
  await bootPopUps(page);
  await clear(page);
  await page.evaluate(async () => {
    const { showToast } = await import('/src/toast.js');
    showToast('Scan complete (12 demos found)', 'success', 30000);
    showToast('Status set to Captured by hand.', 'info', 30000, { action: { label: 'Undo', onClick: () => {} } });
    showToast('3 missing demos were found in another folder.', 'warning', 30000, { action: { label: 'Use all found copies', onClick: () => {} } });
    showToast('Couldn’t delete the take: the file is open in another program.', 'error', 30000);
  });
  await shoot(page, 'messages-new-1200');
});
