// Setup's first question in the new look (setup_question.js): what Studio is used for,
// and which steps that leaves.
import { test, expect } from './fixtures.js';
import { bootNewLook } from './new-settings-pages-data.js';
import { HIGHLIGHTS_VERSION } from '../../src/scan_version.js';

const FRESH = { setup_use: '', setup_dismissed: false, hl_path: '', hlae_path: '', ffmpeg_path: '', target_drives: [], render_export_dirs: [], capture_fps: 120, render_codec: 'prores_422' };
const title = (page) => page.locator('.shell-title');
const names = (page) => page.locator('.setup-page-step-name');
const saved = (page, key) => page.evaluate((k) => window.__saved.at(-1)?.[k], key);
const notice = (page) => page.locator('#setup-card');
const line = (page, id) => page.locator(`.shell-item[data-page="${id}"]`);

test('a fresh install starts with the question, and Next takes the answer that is ticked', async ({ page }) => {
  await bootNewLook(page, { settings: FRESH });
  await expect(title(page)).toHaveText('Set up DoD Studio');
  await expect(page.locator('#setup-step-title')).toHaveText('1. What do you want DoD Studio for?');
  await expect(names(page)).toHaveText(['What for', 'Half-Life', 'HLAE', 'FFmpeg', 'Captures', 'Clips', 'Demos']);
  await expect(page.getByRole('radio', { name: 'Capture and render clips for me', exact: true })).toBeChecked();
  await expect(page.getByRole('radio', { name: 'Editing', exact: true })).toBeChecked();
  await page.locator('#setup-next-btn').click();
  await expect(page.locator('#setup-step-title')).toHaveText('2. Set up Day of Defeat for movies');
  await expect(page.locator('.setup-page-step-note').first()).toHaveText('Capture and render, for editing');
  await expect.poll(() => saved(page, 'setup_use')).toBe('editing');
  expect([await saved(page, 'render_codec'), await saved(page, 'capture_fps')]).toEqual(['prores_422', 120]);
});

test('watching and sharing sets the codec and frame rate, and another answer takes them back', async ({ page }) => {
  await bootNewLook(page, { settings: FRESH });
  await page.getByRole('radio', { name: 'Watching and sharing', exact: true }).check();
  await expect.poll(() => saved(page, 'setup_use')).toBe('sharing');
  await expect.poll(() => saved(page, 'render_codec')).toBe('h264');
  expect(await saved(page, 'capture_fps')).toBe(60);
  await page.getByRole('radio', { name: 'Watch and look through demos', exact: true }).check();
  await expect(names(page)).toHaveText(['What for', 'Half-Life', 'HLAE', 'Demos']);
  await expect.poll(() => saved(page, 'setup_use')).toBe('demos');
  await expect.poll(() => saved(page, 'render_codec')).toBe('prores_422');
  expect(await saved(page, 'capture_fps')).toBe(120);
});

test('just the commands asks for two steps, by keyboard too', async ({ page }) => {
  await bootNewLook(page, { settings: FRESH });
  await page.getByRole('radio', { name: 'Capture and render clips for me', exact: true }).focus();
  await page.keyboard.press('ArrowDown');
  const commands = page.getByRole('radio', { name: 'Just the in-game commands, I record myself', exact: true });
  await expect(commands).toBeChecked();
  await expect(commands).toBeFocused();
  await expect(names(page)).toHaveText(['What for', 'Half-Life', 'HLAE']);
  await page.locator('.setup-page-step').last().click();
  await expect(page.locator('#setup-next-btn')).toHaveText('Finish');
  await page.locator('#setup-next-btn').click();
  await expect(title(page)).toHaveText('Demos');
  await expect.poll(() => saved(page, 'setup_closed')).toBe(true);
  // Today's look still opens Setup when something goes missing.
  expect(await saved(page, 'setup_dismissed')).toBe(false);
  // One line in place of the checklist, for what the answer needs alone.
  await expect(notice(page)).toContainText("Setup isn't finished: Half-Life and HLAE are missing.");
  await expect(page.locator('#master-demo-table')).toBeVisible();
  await notice(page).getByRole('button', { name: 'Open Setup' }).click();
  await expect(page.locator('#setup-step-title')).toHaveText('2. Set up Day of Defeat for movies');
});

for (const [how, leave] of [
  ['skipping it', (page) => page.locator('#setup-skip-btn').click()],
  ['going to another page', (page) => line(page, 'demos').click()],
]) {
  test(`${how} keeps Setup from opening by itself again`, async ({ page }) => {
    await bootNewLook(page, { settings: FRESH });
    await leave(page);
    await expect(title(page)).toHaveText('Demos');
    await expect.poll(() => saved(page, 'setup_closed')).toBe(true);
    // Still unanswered: the line on Demos goes to it, and only leaving it answers.
    await notice(page).getByRole('button', { name: 'Open Setup' }).click();
    await expect(page.locator('#setup-step-title')).toHaveText('1. What do you want DoD Studio for?');
    expect(await saved(page, 'setup_use')).toBe('');
  });
}

for (const [who, settings] of [
  ['skipped it unanswered', { setup_closed: true }],
  ['answered and left', { setup_use: 'commands', setup_closed: true }],
  ["skipped today's Setup", { setup_dismissed: true }],
]) {
  test(`a start stays on Demos for someone who ${who}`, async ({ page }) => {
    await bootNewLook(page, { settings: { ...FRESH, ...settings } });
    await expect(notice(page)).toBeVisible();
    await expect(title(page)).toHaveText('Demos');
  });
}

const SET_UP = { hl_path: 'D:/Games/Half-Life/hl.exe', hlae_path: 'D:/HLAE/HLAE.exe' };

test('a start that finds everything there is done with Setup, Finish or not', async ({ page }) => {
  await bootNewLook(page, { settings: { ...FRESH, ...SET_UP, setup_use: 'commands' } });
  await expect.poll(() => saved(page, 'setup_closed')).toBe(true);
  await expect(title(page)).toHaveText('Demos');
  await expect(notice(page)).toBeHidden();
});

test('someone set up without the question is not asked it', async ({ page }) => {
  // The window coming to the front mid-check must not make Studio look unset.
  await page.addInitScript(() => document.addEventListener('DOMContentLoaded', () => {
    window.__mockInvokeHandlers['plugin:app|version'] = () => '1.0.0';
    const slow = window.__mockInvokeHandlers.diagnose_executable_paths;
    let first = true;
    window.__mockInvokeHandlers.diagnose_executable_paths = async (args) => {
      if (first) { first = false; setTimeout(() => window.dispatchEvent(new Event('focus')), 0); }
      await new Promise((r) => setTimeout(r, 60));
      return slow(args);
    };
  }));
  // The start-up's other one-time looks ran before, so none of them saves.
  const before = { pinned_folders_reviewed: true, rescan_offered_for: `1.0.0+h${HIGHLIGHTS_VERSION}` };
  await bootNewLook(page, { settings: { ...FRESH, ...SET_UP, ...before, target_drives: ['D:/captures'] } });
  // Saved, so that something missing later asks nothing either.
  await expect.poll(() => saved(page, 'setup_use')).toBe('capture');
  await page.waitForTimeout(400);
  await expect(title(page)).toHaveText('Demos');
  await page.evaluate(() => document.querySelector('#setup-menu-btn').click());
  await expect(names(page)).toHaveText(['Half-Life', 'HLAE', 'FFmpeg', 'Captures', 'Clips', 'Demos']);
});

test('an answer without the Demos step scans no folder it suggested', async ({ page }) => {
  await bootNewLook(page, { settings: { ...FRESH, hl_path: SET_UP.hl_path } });
  await page.locator('.setup-page-step').last().click();
  await expect(page.locator('#setup-step-content')).toContainText('dod');
  await page.locator('.setup-page-step').first().click();
  await page.getByRole('radio', { name: 'Just the in-game commands, I record myself', exact: true }).check();
  await page.locator('.setup-page-step').last().click();
  await page.locator('#setup-next-btn').click();
  await expect(title(page)).toHaveText('Demos');
  expect(await page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'scan_directory').length)).toBe(0);
});

test('the keyboard stays on Open Setup when the window comes back to the front', async ({ page }) => {
  await bootNewLook(page, { settings: { ...FRESH, setup_closed: true } });
  const open = notice(page).getByRole('button', { name: 'Open Setup' });
  await open.focus();
  const checks = () => page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'diagnose_executable_paths').length);
  const before = await checks();
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await expect.poll(checks).toBeGreaterThan(before);
  await page.waitForTimeout(100);
  await expect(open).toBeFocused();
});

test('someone who already used Studio is never asked, and Setup stays closed', async ({ page }) => {
  await bootNewLook(page, { settings: { ...FRESH, setup_use: 'capture' } });
  await expect(notice(page)).toContainText('Half-Life, HLAE and a capture folder are missing.');
  await expect(title(page)).toHaveText('Demos');
  await page.evaluate(() => document.querySelector('#setup-menu-btn').click());
  await expect(names(page)).toHaveText(['Half-Life', 'HLAE', 'FFmpeg', 'Captures', 'Clips', 'Demos']);
  await line(page, 'demos').click();
  await expect(title(page)).toHaveText('Demos');
  expect(await saved(page, 'setup_dismissed')).not.toBe(true);
});

test('Settings changes the answer and nothing else', async ({ page }) => {
  await bootNewLook(page, { settings: { ...FRESH, setup_use: 'sharing', setup_closed: true, render_codec: 'h264', capture_fps: 60 } });
  await line(page, 'settings').click();
  const row = page.locator('.page-row[data-row="setupUse"] select');
  await expect(row).toHaveValue('capture');
  await row.selectOption('commands');
  await expect.poll(() => saved(page, 'setup_use')).toBe('commands');
  expect([await saved(page, 'render_codec'), await saved(page, 'capture_fps')]).toEqual(['h264', 60]);
  await page.evaluate(() => document.querySelector('#setup-menu-btn').click());
  await expect(names(page)).toHaveText(['What for', 'Half-Life', 'HLAE']);
  // Back again, the question is still one of the steps, with the answer it had.
  await line(page, 'settings').click();
  await row.selectOption('capture');
  await expect.poll(() => saved(page, 'setup_use')).toBe('sharing');
});

test("finishing today's Setup leaves nothing to ask in the new look", async ({ page }) => {
  await bootNewLook(page, { settings: { ...FRESH, new_ui: false } });
  await page.locator('#setup-steps li').last().click();
  await page.locator('#setup-next-btn').click();
  await expect.poll(() => saved(page, 'setup_use')).toBe('capture');
  expect(await saved(page, 'setup_dismissed')).toBe(false);
});

test("today's look has no question and no row for it", async ({ page }) => {
  await bootNewLook(page, { settings: { ...FRESH, new_ui: false } });
  await expect(page.locator('#setup-modal')).toBeVisible();
  await expect(page.locator('#setup-step-title')).toHaveText('1. Set up Day of Defeat for movies');
  await expect(page.locator('#setup-steps li')).toHaveCount(6);
  await page.locator('#setup-skip-btn').click();
  await expect(notice(page)).toContainText('Finish setting up');
  await page.locator('[data-capture-subtab="configuration"]').click();
  await expect(page.locator('#new-ui-row')).toBeVisible();
  await expect(page.locator('#setup-use-row')).toBeHidden();
});

for (const size of [{ width: 800, height: 600 }, { width: 1440, height: 900 }]) {
  test(`the question fits the window, ${size.width}x${size.height}`, async ({ page }) => {
    await page.setViewportSize(size);
    await bootNewLook(page, { settings: FRESH });
    for (const id of ['#setup-skip-btn', '#setup-next-btn']) await expect(page.locator(id)).toBeInViewport({ ratio: 1 });
    const spill = (selector) => page.locator(selector).evaluate((el) => el.scrollWidth - el.clientWidth);
    expect([await spill('.setup-page'), await spill('#setup-step-content')]).toEqual([0, 0]);
  });
}
