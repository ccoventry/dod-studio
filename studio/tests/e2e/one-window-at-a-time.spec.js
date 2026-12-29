// Windows and questions that open by themselves come one at a time, and the one about
// unsaved changes can always be answered, in both looks: a second one opened over the
// first, or beneath it where no click reached it.
import { test, expect } from './fixtures.js';
import { bootPopUps, openPopUp, POP_UPS } from './new-pop-ups-data.js';

const ORPHAN = POP_UPS.obsRecording[2];
const RECOVERY = POP_UPS.recovery[2].recovery;
/** Longer than two of a waiting window's looks at whether the screen is free. */
const TWO_LOOKS_MS = 700;

for (const on of [true, false]) {
  const look = on ? 'the new look' : 'today’s look';

  test(`Setup opens at start only once the interrupted renders are answered, in ${look}`, async ({ page }) => {
    await bootPopUps(page, { on, settings: { setup_dismissed: false }, recovery: RECOVERY });
    const recovery = await openPopUp(page, 'recovery');
    const setup = page.locator('#setup-modal');
    await page.waitForTimeout(TWO_LOOKS_MS);
    await expect(setup).toBeHidden();
    await recovery.locator('#render-recovery-discard-btn').click();
    await expect(setup).toBeVisible();
  });

  test(`closing Studio over an open question asks about unsaved changes on top of it, in ${look}`, async ({ page }) => {
    await bootPopUps(page, { on });
    const question = await openPopUp(page, 'question');
    await page.evaluate(() => { window.__mockCloseWindow(); });
    const unsaved = page.locator('#unsaved-changes-modal');
    await expect(unsaved).toBeVisible();
    // The keyboard is in it, and Esc doesn't answer the question beneath.
    await page.keyboard.press('Tab');
    expect(await unsaved.evaluate((modal) => modal.contains(document.activeElement))).toBe(true);
    await page.keyboard.press('Escape');
    await expect(question).toBeVisible();
    // A click that something covers fails here.
    await unsaved.locator('#unsaved-changes-cancel-btn').click({ timeout: 3000 });
    await expect(unsaved).toBeHidden();
    // The question is still there to answer.
    await question.getByRole('button', { name: 'Cancel' }).click();
    await expect(question).toBeHidden();
  });
}

test('Setup opens at start only once the question about OBS is answered', async ({ page }) => {
  await bootPopUps(page, { ...ORPHAN, settings: { ...ORPHAN.settings, setup_dismissed: false }, slow: { diagnose_executable_paths: 1500 } });
  const question = await openPopUp(page, 'obsRecording');
  const setup = page.locator('#setup-modal');
  await page.waitForTimeout(1500 + TWO_LOOKS_MS);
  await expect(setup).toBeHidden();
  await question.getByRole('button', { name: 'Leave it' }).click();
  await expect(setup).toBeVisible();
  await page.waitForTimeout(TWO_LOOKS_MS);
  await expect(question).toBeHidden();
});

test('the question about OBS waits for Setup when OBS answers late', async ({ page }) => {
  await bootPopUps(page, { ...ORPHAN, settings: { ...ORPHAN.settings, setup_dismissed: false }, slow: { obs_check_orphan: 2500 } });
  const setup = page.locator('#setup-modal');
  const question = page.locator('#themed-confirm-modal');
  await expect(setup).toBeVisible();
  await page.waitForTimeout(2500 + TWO_LOOKS_MS);
  await expect(question).toBeHidden();
  await setup.locator('#setup-skip-btn').click();
  await expect(question.locator('h2')).toHaveText('OBS is still recording');
});
