// "A newer HLAE is out" in the real page (#1492): the daily look at start, the
// note on Setup's HLAE step with its button, and the setting that stops both.
import { test, expect, waitForBoot } from './fixtures.js';

const URL = 'https://github.com/advancedfx/advancedfx/releases/tag/v2.195.0';

// `known`: the last look before this start had found 2.195.0; `finds`: a look
// now finds it.
async function boot(page, { settings = {}, known = false, finds = false } = {}) {
  await page.addInitScript(({ saved, before, found, url }) => {
    const newer = { latest: '2.195.0', installed: '2.192.4', tested: '2.194.0', untested: true, url };
    let answer = before ? newer : null;
    window.__mockInvokeHandlers = {
      get_settings: () => ({
        setup_dismissed: true, hl_path: 'C:/Half-Life/hl.exe', hlae_path: 'C:/HLAE/HLAE.exe', ...saved,
      }),
      diagnose_executable_paths: ({ paths }) => paths.map((p) => (p ? 'ok' : 'empty')),
      list_game_folders: () => ['dod'],
      game_folder_language_file: () => null,
      hook_dll_override_allowed: () => true, // a build that can show the new look
      look_for_newer_hlae: () => { if (found) answer = newer; return found; },
      newer_hlae: () => answer,
    };
  }, { saved: settings, before: known, found: finds, url: URL });
  await page.goto('/index.html');
  await waitForBoot(page);
}

/** Ticks or unticks the setting, as a click on it does. */
const setBox = (page, on) => page.evaluate((ticked) => {
  const box = document.querySelector('#config-auto-check-hlae');
  box.checked = ticked;
  box.dispatchEvent(new Event('change'));
}, on);

async function openHlaeStep(page) {
  await page.evaluate(() => document.querySelector('#setup-menu-btn').click());
  await expect(page.locator('#setup-modal')).toBeVisible();
  await page.locator('#setup-steps li', { hasText: 'HLAE' }).click();
}

const calls = (page, cmd) => page.evaluate((name) => window.__mockInvocations.filter((c) => c.cmd === name), cmd);

test("a look at start puts the note on Setup's HLAE step, and its button opens that release", async ({ page }) => {
  await boot(page, { finds: true });
  await openHlaeStep(page);
  const note = page.locator('#setup-hlae-newer');
  await expect(note).toContainText('HLAE 2.195.0 is out. You have 2.192.4.');
  await page.locator('#setup-hlae-newer-open').click();
  await expect.poll(async () => JSON.stringify(await calls(page, 'plugin:opener|open_url'))).toContain(URL);
  expect(await calls(page, 'look_for_newer_hlae')).toHaveLength(1);
});

test('the new look looks at start too, with Setup finished, and its list of steps says it', async ({ page }) => {
  await boot(page, { settings: { new_ui: true, setup_use: 'editing', target_drives: ['D:/captures'] }, finds: true });
  await expect.poll(async () => (await calls(page, 'look_for_newer_hlae')).length).toBe(1);
  await page.evaluate(() => document.querySelector('#setup-menu-btn').click());
  const step = page.locator('.setup-page-step').filter({ has: page.getByText('HLAE', { exact: true }) });
  await expect(step.locator('.setup-page-step-note')).toHaveText('2.195.0 is out · C:/HLAE/HLAE.exe');
  await step.click();
  await expect(page.locator('#setup-hlae-newer')).toBeVisible();
});

test('no newer HLAE, no note', async ({ page }) => {
  await boot(page);
  await openHlaeStep(page);
  await expect(page.locator('#setup-step-content')).toContainText('Found HLAE.');
  await expect(page.locator('#setup-hlae-newer')).toHaveCount(0);
});

test('turned off, Studio neither looks nor shows what an earlier look found', async ({ page }) => {
  await boot(page, { settings: { auto_check_hlae: false }, known: true });
  await openHlaeStep(page);
  await expect(page.locator('#setup-step-content')).toContainText('Found HLAE.');
  await expect(page.locator('#setup-hlae-newer')).toHaveCount(0);
  expect(await calls(page, 'look_for_newer_hlae')).toHaveLength(0);
});

test("settings from before it follow Studio's own update check", async ({ page }) => {
  await boot(page, { settings: { auto_check_updates: false } });
  await expect(page.locator('#config-auto-check-hlae')).not.toBeChecked();
  expect(await calls(page, 'look_for_newer_hlae')).toHaveLength(0);
});

test('turning it on saves it, looks at once and shows the note', async ({ page }) => {
  await boot(page, { settings: { auto_check_hlae: false }, finds: true });
  await setBox(page, true);
  await expect.poll(async () => (await calls(page, 'look_for_newer_hlae')).length).toBe(1);
  await expect.poll(async () => JSON.stringify(await calls(page, 'save_settings'))).toContain('"auto_check_hlae":true');
  await openHlaeStep(page);
  await expect(page.locator('#setup-hlae-newer')).toContainText('2.195.0');
});

test('turning it off saves it and takes the note away', async ({ page }) => {
  await boot(page, { known: true });
  await openHlaeStep(page);
  await expect(page.locator('#setup-hlae-newer')).toHaveCount(1);
  await setBox(page, false);
  await expect(page.locator('#setup-hlae-newer')).toHaveCount(0);
  await expect.poll(async () => JSON.stringify(await calls(page, 'save_settings'))).toContain('"auto_check_hlae":false');
  expect(await calls(page, 'look_for_newer_hlae')).toHaveLength(1); // the one at start
});

test('turned off while a look is out, its answer is not shown', async ({ page }) => {
  await page.addInitScript(() => { window.__look = Promise.withResolvers(); });
  await boot(page, { known: true });
  await page.evaluate(() => { window.__mockInvokeHandlers.look_for_newer_hlae = () => window.__look.promise; });
  await setBox(page, true);
  await expect.poll(async () => (await calls(page, 'look_for_newer_hlae')).length).toBe(2);
  await setBox(page, false);
  await page.evaluate(() => window.__look.resolve(true));
  await openHlaeStep(page);
  await expect(page.locator('#setup-step-content')).toContainText('Found HLAE.');
  await expect(page.locator('#setup-hlae-newer')).toHaveCount(0);
});

test('a look that fails says nothing on screen and leaves the last answer', async ({ page }) => {
  await boot(page, { known: true });
  await page.evaluate(() => {
    window.__mockInvokeHandlers.look_for_newer_hlae = () => Promise.reject('offline');
  });
  await setBox(page, true);
  await expect.poll(async () => (await calls(page, 'look_for_newer_hlae')).length).toBe(2);
  await openHlaeStep(page);
  await expect(page.locator('#setup-hlae-newer')).toContainText('2.195.0');
  await expect(page.locator('#toast-container .toast', { hasText: /hlae|offline/i })).toHaveCount(0);
});

test('an older settings file with update checks on looks too', async ({ page }) => {
  await boot(page, { settings: { auto_check_updates: true } });
  await expect(page.locator('#config-auto-check-hlae')).toBeChecked();
  await expect.poll(async () => (await calls(page, 'look_for_newer_hlae')).length).toBe(1);
});

test("another program's .exe in the HLAE field gets no note", async ({ page }) => {
  await boot(page, { settings: { hlae_path: 'C:/HLAE/hl.exe' }, known: true });
  await openHlaeStep(page);
  await expect(page.locator('#setup-step-content')).toContainText('hl.exe');
  await expect(page.locator('#setup-hlae-newer')).toHaveCount(0);
});

for (const [what, getSettings] of [
  ['could not be read', () => Promise.reject('could not read the settings')],
  ['stopped filling the form', () => ({
    setup_dismissed: true, auto_check_hlae: false, get update_channel() { throw new Error('bad channel'); }, // read before the box is filled
  })],
]) {
  test(`settings that ${what} never send a look`, async ({ page }) => {
    await page.addInitScript(`window.__mockInvokeHandlers = { get_settings: ${getSettings} };`);
    await page.goto('/index.html');
    await waitForBoot(page);
    await expect(page.locator('#config-auto-check-hlae')).not.toBeChecked();
    expect(await calls(page, 'look_for_newer_hlae')).toHaveLength(0);
  });
}
