// The new look's Clips page asking for what a capture or a render still lacks, as its
// button is pressed (capture_needs.js, #1599). The real app shell with a project open.
import { test, expect } from './fixtures.js';
import { bootClips, makeProject, openMenu } from './new-clips-page-data.js';
import { endBatch, goTo, startBatch } from './new-clips-batch-data.js';

const run = (page) => page.locator('.clips-run-btn');
const dialog = (page) => page.getByRole('dialog', { name: /^Before Studio can/ });
const need = (page, key) => dialog(page).locator(`[data-need="${key}"]`);
const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c).map((i) => i.args), cmd);
const lastSaved = (page, key) => page.evaluate((k) => window.__mockInvocations.filter((i) => i.cmd === 'save_settings').at(-1)?.args.settings[k], key);
/** The next picker answers with `path`. */
const willPick = (page, path) => page.evaluate((p) => { window.__mockInvokeHandlers['plugin:dialog|open'] = () => p; }, path);
const COMMANDS_ONLY = { setup_use: 'commands', setup_closed: true, target_drives: [], hlae_path: '' };

test('Capture asks for HLAE and a folder, then captures', async ({ page }) => {
  await bootClips(page, { settings: COMMANDS_ONLY });
  await expect(run(page)).toHaveAttribute('aria-disabled', 'false');
  await expect(run(page)).toHaveAttribute('title', /Studio asks for HLAE and a capture folder first\.$/);
  await run(page).click();
  const go = dialog(page).getByRole('button', { name: /^Capture \d clips?$/ });
  await expect(go).toBeDisabled();
  await expect(need(page, 'hlae').getByRole('button', { name: 'Browse: HLAE' })).toBeFocused();
  await expect(need(page, 'captures')).toContainText('Not set yet');

  await willPick(page, 'C:/HLAE/AfxHook.exe');
  await need(page, 'hlae').getByRole('button', { name: 'Browse: HLAE' }).click();
  await expect(need(page, 'hlae')).toContainText('That is AfxHook.exe, not HLAE.exe.');
  await willPick(page, 'C:/HLAE/HLAE.exe');
  await need(page, 'hlae').getByRole('button', { name: 'Browse: HLAE' }).click();
  await expect(need(page, 'hlae')).toContainText('C:/HLAE/HLAE.exe');
  await expect(go).toBeDisabled();
  await willPick(page, 'D:/captures');
  await need(page, 'captures').getByRole('button', { name: 'Add a folder: Where captures go' }).click();
  await expect(need(page, 'captures')).toContainText('D:/captures');
  await expect(go).toBeEnabled();
  await go.click();
  await expect(dialog(page)).toHaveCount(0);
  await expect.poll(async () => (await calls(page, 'start_capture_batch')).length).toBe(1);
  // Setup asks for a capture's steps from now on.
  await expect.poll(() => lastSaved(page, 'setup_use')).toBe('editing');
});

test('without a folder for finished clips it can still only capture', async ({ page }) => {
  await bootClips(page, { settings: { finish_clips_after_batch: true }, exportDir: '' });
  await run(page).click();
  await expect(dialog(page).locator('.page-row-label')).toHaveText(['Where finished clips go']);
  await expect(dialog(page).getByRole('button', { name: /^Capture and render/ })).toBeDisabled();
  await dialog(page).getByRole('button', { name: 'Only capture', exact: true }).click();
  await expect.poll(async () => (await calls(page, 'start_capture_batch')).length).toBe(1);
  expect(await page.locator('#config-finish-clips').inputValue()).toBe('off');
});

test('one clip asks too, and Esc leaves everything as it was', async ({ page }) => {
  await bootClips(page, { settings: COMMANDS_ONLY, exportDir: '' });
  const clip = page.locator('.clip-item').filter({ hasText: 'Through the window' });
  await clip.locator('.clip-action').click();
  await expect(dialog(page)).toContainText('Before Studio can render');
  await page.keyboard.press('Escape');
  await expect(dialog(page)).toHaveCount(0);
  await openMenu(clip);
  await page.locator('.context-menu-item').filter({ hasText: 'Capture again' }).click();
  await expect(dialog(page).getByRole('button', { name: 'Capture this clip' })).toBeDisabled();
  await dialog(page).getByRole('button', { name: 'Cancel' }).click();
  expect(await calls(page, 'start_capture_batch')).toEqual([]);
  expect(await calls(page, 'queue_render_batch')).toEqual([]);
  expect(await page.locator('#config-setup-use').inputValue()).toBe('commands');
});

test('a render alone leaves what Studio is used for as it was', async ({ page }) => {
  await bootClips(page, { settings: COMMANDS_ONLY, exportDir: '' });
  await page.locator('.clip-item').filter({ hasText: 'Through the window' }).locator('.clip-action').click();
  await willPick(page, 'D:/finished');
  await need(page, 'renders').getByRole('button', { name: 'Add a folder: Where finished clips go' }).click();
  await dialog(page).getByRole('button', { name: 'Render 1 clip' }).click();
  await expect.poll(async () => (await calls(page, 'queue_render_batch')).length).toBe(1);
  await expect(page.locator('#config-setup-use')).toHaveValue('commands');
  expect(await lastSaved(page, 'setup_use')).toBe('commands');
});

test('with no Half-Life set, a press opens Setup on it, with a capture\'s steps', async ({ page }) => {
  await bootClips(page, { settings: { ...COMMANDS_ONLY, hl_path: '' } });
  await run(page).click();
  await expect(page.locator('#setup-step-title')).toContainText('Set up Day of Defeat for movies');
  await expect(page.locator('.setup-page-step-name')).toContainText(['Captures']);
  await expect(dialog(page)).toHaveCount(0);
});

test('nothing ticked still comes first', async ({ page }) => {
  await bootClips(page, { settings: COMMANDS_ONLY });
  await page.getByRole('button', { name: 'Untick all' }).click();
  await expect(run(page)).toHaveAttribute('aria-disabled', 'true');
  await expect(run(page)).toHaveAttribute('title', 'Tick a clip first.');
});

test('while a start is being checked the button waits, whatever is missing', async ({ page }) => {
  await bootClips(page, { settings: { finish_clips_after_batch: true }, exportDir: '' });
  await page.evaluate(() => { window.__mockInvokeHandlers.steam_state = () => new Promise(() => {}); });
  await openMenu(page.locator('.clip-item').filter({ hasText: 'Through the window' }));
  await page.locator('.context-menu-item').filter({ hasText: 'Capture again' }).click();
  await expect(run(page)).toHaveAttribute('aria-disabled', 'true');
});

test('rendering what a stopped batch captured asks for the clip folder too', async ({ page }) => {
  await bootClips(page, { exportDir: '' });
  const payload = await startBatch(page);
  await goTo(page, 1);
  await page.locator('#config-finish-clips').evaluate((box) => {
    box.value = 'finish';
    box.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await endBatch(page, payload, { results: ['ok', 'ok', 'left', 'left'], stoppedFor: 'after_clip', endedBy: 'after_clip' });
  await page.locator('.clips-strip').getByRole('button', { name: 'Render the 2 captured' }).click();
  await expect(dialog(page).getByRole('button', { name: 'Render 2 clips' })).toBeDisabled();
  expect(await calls(page, 'queue_render_batch')).toEqual([]);
});

/** A project with folders of its own on this PC, Configuration having none (#1085). */
function bootOwnFolders(page) {
  const folders = { 'this-pc': { destinations: ['F:/own captures'], exports: ['F:/own clips'] } };
  const project = JSON.stringify({ ...JSON.parse(makeProject()), schema: 3, settings: { folders } });
  return bootClips(page, { project, settings: { pc_id: 'this-pc', target_drives: [] }, exportDir: '' });
}

test("a capture asks for no folder when the open project has its own", async ({ page }) => {
  await bootOwnFolders(page);
  await expect(run(page)).toHaveAttribute('aria-disabled', 'false');
  await expect(run(page)).not.toHaveAttribute('title', /Studio asks/);
  await run(page).click();
  await expect.poll(async () => (await calls(page, 'start_capture_batch')).length).toBe(1);
  await expect(dialog(page)).toHaveCount(0);
});

test("a render asks for no folder when the open project has its own", async ({ page }) => {
  await bootOwnFolders(page);
  await page.locator('.clip-item').filter({ hasText: 'Through the window' }).locator('.clip-action').click();
  await expect.poll(async () => (await calls(page, 'queue_render_batch')).length).toBe(1);
  expect((await calls(page, 'queue_render_batch'))[0].payload.export_directories).toEqual(['F:/own clips']);
  await expect(dialog(page)).toHaveCount(0);
});
