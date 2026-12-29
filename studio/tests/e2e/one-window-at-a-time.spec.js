// Windows and questions that open by themselves come one at a time, and the one about
// unsaved changes can always be answered, in both looks: a second one opened over the
// first, or beneath it where no click reached it.
import { test, expect } from './fixtures.js';
import { bootPopUps, openPopUp, POP_UPS } from './new-pop-ups-data.js';

const ORPHAN = POP_UPS.obsRecording[2];
/** Someone Setup opens for by itself: nothing set, answered or skipped. */
const UNSET = { setup_dismissed: false, setup_use: '' };
const RECOVERY = POP_UPS.recovery[2].recovery;
/** Longer than two of a waiting window's looks at whether the screen is free. */
const TWO_LOOKS_MS = 700;
/** Setup's step, in its window in today's look and on its page in the new one. */
const setupOn = (page) => page.locator('#setup-step-title');
const openSetup = (page) => page.evaluate(() => document.querySelector('#setup-menu-btn').click());

for (const on of [true, false]) {
  const look = on ? 'the new look' : 'today’s look';

  test(`Setup opens at start only once the interrupted renders are answered, in ${look}`, async ({ page }) => {
    await bootPopUps(page, { on, settings: UNSET, recovery: RECOVERY, slow: { diagnose_executable_paths: 1500 } });
    const recovery = await openPopUp(page, 'recovery');
    await page.waitForTimeout(1500 + TWO_LOOKS_MS);
    await expect(setupOn(page)).toBeHidden();
    await recovery.locator('#render-recovery-discard-btn').click();
    await expect(setupOn(page)).toBeVisible();
  });

  test(`Setup opened from the menu as Studio starts, then skipped, doesn't open again, in ${look}`, async ({ page }) => {
    await bootPopUps(page, { on, settings: UNSET, slow: { find_installs: 2500 } });
    await openSetup(page);
    await expect(setupOn(page)).toBeVisible();
    await page.waitForTimeout(2500 + TWO_LOOKS_MS);
    await page.locator('#setup-skip-btn').click();
    await expect(setupOn(page)).toBeHidden();
    await page.waitForTimeout(TWO_LOOKS_MS);
    await expect(setupOn(page)).toBeHidden();
  });

  test(`the rescan offer after an update waits for the interrupted renders, in ${look}`, async ({ page }) => {
    const outdated = JSON.stringify({ version: 1, demos: [{ path: 'D:/demos/old.dem', name: 'old.dem', streaks: [] }] });
    await bootPopUps(page, {
      on, recovery: RECOVERY, project: outdated, slow: { diagnose_executable_paths: 1500 },
      settings: { recent_projects: ['D:/p/monday.dodstudio', 'D:/p/league.dodstudio'], rescan_offered_for: '0.0.1' },
    });
    const recovery = await openPopUp(page, 'recovery');
    const offer = page.locator('#rescan-recent-modal');
    await page.waitForTimeout(1500 + TWO_LOOKS_MS);
    await expect(offer).toBeHidden();
    await recovery.locator('#render-recovery-discard-btn').click();
    await expect(offer).toBeVisible();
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
  await bootPopUps(page, { ...ORPHAN, settings: { ...ORPHAN.settings, ...UNSET }, slow: { diagnose_executable_paths: 1500 } });
  const question = await openPopUp(page, 'obsRecording');
  await page.waitForTimeout(1500 + TWO_LOOKS_MS);
  await expect(setupOn(page)).toBeHidden();
  await question.getByRole('button', { name: 'Leave it' }).click();
  await expect(setupOn(page)).toBeVisible();
  await page.waitForTimeout(TWO_LOOKS_MS);
  await expect(question).toBeHidden();
});

test('the question about OBS, answered late, opens over the Setup page and leaves it there', async ({ page }) => {
  await bootPopUps(page, { ...ORPHAN, settings: { ...ORPHAN.settings, ...UNSET }, slow: { obs_check_orphan: 2500 } });
  await expect(setupOn(page)).toBeVisible();
  const question = await openPopUp(page, 'obsRecording');
  await question.getByRole('button', { name: 'Leave it' }).click();
  await expect(question).toBeHidden();
  await expect(setupOn(page)).toBeVisible();
});

test('Setup stays closed at start with everything set, however often its check is asked for again', async ({ page }) => {
  // Coming back to the window asks again, and overtakes the check the start waits on.
  await page.addInitScript(() => {
    const again = setInterval(() => window.dispatchEvent(new Event('focus')), 200);
    setTimeout(() => clearInterval(again), 3000);
  });
  await bootPopUps(page, {
    settings: { ...UNSET, hl_path: 'D:/Games/HL/hl.exe', hlae_path: 'D:/Games/HLAE/HLAE.exe', target_drives: ['D:/Captures'] },
    slow: { diagnose_executable_paths: 600 },
  });
  await page.waitForTimeout(3000 + 600 + TWO_LOOKS_MS);
  await expect(setupOn(page)).toBeHidden();
});
