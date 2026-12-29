// The right-click menus of Open Recent and of the project's name in the new
// look (project_menus.js, #1111), in the real app shell.
import { test, expect, waitForBoot } from './fixtures.js';

test.use({ permissions: ['clipboard-read', 'clipboard-write'] });

const MONDAY = 'D:/p/monday.dodstudio';
const GONE = 'D:/p/gone.dodstudio';

const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c).map((i) => i.args), cmd);

async function boot(page, { newUi = false } = {}) {
  await page.addInitScript(({ recent, gone, on }) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, recent_projects: recent, new_ui: on }),
      hook_dll_override_allowed: () => true,
      files_exist: ({ paths }) => paths.map((p) => p !== gone),
      load_project_session: () => JSON.stringify({ version: '0.12.0', demos: [] }),
    };
  }, { recent: [MONDAY, GONE], gone: GONE, on: newUi });
  await page.goto('/index.html');
  await waitForBoot(page);
  // The start-up look for outdated projects reads each one that is there (rescan_recent.js).
  await expect.poll(() => calls(page, 'load_project_session')).toEqual([{ path: MONDAY }]);
  await page.evaluate(() => { window.__mockInvocations.length = 0; });
}

const menu = (page) => page.locator('.context-menu');
const item = (page, label) => menu(page).getByRole('menuitem', { name: label, exact: true });
const row = (page, name) => page.locator('.recent-project-item', { hasText: name });
const file = (page) => page.locator('.menu-dropdown[data-menu="file"]');

async function openRecent(page) {
  await page.locator('#file-menu-btn').click();
  await page.locator('#recent-projects-menu').hover();
  await expect(row(page, 'gone')).toHaveClass(/missing/);
}

test('a line of Open Recent stays in sight beside its menu, and Remove from List takes it off without opening it', async ({ page }) => {
  await boot(page);
  await openRecent(page);
  await row(page, 'monday').click({ button: 'right' });
  await expect(menu(page)).toHaveAccessibleName('Actions for monday.dodstudio');
  await item(page, 'Remove from List').hover();
  await expect(row(page, 'monday')).toBeVisible();
  await item(page, 'Remove from List').click();
  await expect(menu(page)).toHaveCount(0);
  await expect(file(page)).not.toHaveClass(/open/);
  await expect(page.locator('.recent-project-item')).toHaveCount(1);
  expect(await calls(page, 'load_project_session')).toEqual([]);
  expect(JSON.stringify(await page.evaluate(() => window.__mockInvocations))).toContain(`took ${MONDAY} off Open Recent`);
});

test('Open Folder says so when the file has gone since, and logs no folder opened', async ({ page }) => {
  await boot(page);
  await openRecent(page);
  await row(page, 'monday').click({ button: 'right' });
  await page.evaluate(() => { window.__mockInvokeHandlers.files_exist = ({ paths }) => paths.map(() => false); });
  await item(page, 'Open Folder in Explorer').click();
  await expect(page.locator('.toast', { hasText: `Session file not found: ${MONDAY}` })).toBeVisible();
  expect(await calls(page, 'reveal_in_explorer')).toEqual([]);
  expect(JSON.stringify(await page.evaluate(() => window.__mockInvocations))).not.toContain('opened the folder of');
});

test('the menu\'s arrows are not the queue\'s behind it', async ({ page }) => {
  await boot(page);
  await openRecent(page);
  // Heard as the queue's own listener would.
  await page.evaluate(() => { window.__heard = []; document.addEventListener('keydown', (e) => window.__heard.push(e.key)); });
  await row(page, 'monday').focus();
  await page.keyboard.press('Shift+F10');
  await page.evaluate(() => { window.__heard.length = 0; });
  await page.keyboard.press('ArrowDown');
  await expect(menu(page).locator('.context-menu-item.active')).toHaveText('Copy Path');
  expect(await page.evaluate(() => window.__heard)).toEqual([]);
  await expect(file(page)).toHaveClass(/open/);
});

test('after Esc the list goes on: by the arrows, and shut by the mouse on another item', async ({ page }) => {
  await boot(page);
  await openRecent(page);
  await row(page, 'monday').click({ button: 'right' });
  await page.keyboard.press('Escape');
  await expect(row(page, 'monday')).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(row(page, 'gone')).toBeFocused();
  await page.locator('#save-project-btn').hover();
  await expect(row(page, 'gone')).toBeHidden();
  await expect(file(page)).toHaveClass(/open/);
});

test('a pick by key closes File, and the line is not opened', async ({ page }) => {
  await boot(page);
  await openRecent(page);
  await row(page, 'monday').focus();
  await page.keyboard.press('Shift+F10');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe(MONDAY);
  await expect(file(page)).not.toHaveClass(/open/);
  await page.keyboard.press('Enter');
  expect(await calls(page, 'load_project_session')).toEqual([]);
});

test('the menu goes when its list does, and a dimmed item closes neither', async ({ page }) => {
  await boot(page);
  await openRecent(page);
  await row(page, 'gone').click({ button: 'right' });
  await item(page, 'Open Folder in Explorer').click({ force: true });
  await expect(menu(page)).toHaveCount(1);
  await expect(file(page)).toHaveClass(/open/);
  await page.keyboard.press('Alt+f');
  await expect(menu(page)).toHaveCount(0);
  await expect(file(page)).toHaveClass(/open/);
});

test('a list drawn again under the menu gives the focus to the same line', async ({ page }) => {
  await boot(page);
  await openRecent(page);
  await page.locator('#file-menu-btn').click();
  await page.evaluate(() => {
    window.__mockInvokeHandlers.files_exist = ({ paths }) => new Promise((resolve) => { window.__answer = () => resolve(paths.map(() => true)); });
  });
  await page.locator('#file-menu-btn').click();
  await page.locator('#recent-projects-menu').hover();
  await row(page, 'monday').focus();
  await page.keyboard.press('Shift+F10');
  await page.evaluate(() => window.__answer());
  await expect(row(page, 'gone')).not.toHaveClass(/missing/);
  await page.keyboard.press('Escape');
  await expect(row(page, 'monday')).toBeFocused();
});

test('a session file that is gone has no folder to show, and its path can still be copied', async ({ page }) => {
  await boot(page);
  await openRecent(page);
  await row(page, 'gone').click({ button: 'right' });
  await expect(item(page, 'Open Folder in Explorer')).toHaveAttribute('title', 'Session file not found');
  await item(page, 'Copy Path').click();
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe(GONE);
});

test('from the keys, the menu has the arrows, and Esc goes back to the line in the open list', async ({ page }) => {
  await boot(page);
  await openRecent(page);
  await page.keyboard.press('ArrowDown');
  await page.locator('#recent-projects-menu').focus();
  await page.keyboard.press('ArrowRight');
  await expect(row(page, 'monday')).toBeFocused();
  await page.keyboard.press('Shift+F10');
  await page.keyboard.press('ArrowDown');
  await expect(menu(page).locator('.context-menu-item.active')).toHaveText('Copy Path');
  await page.keyboard.press('Escape');
  await expect(menu(page)).toHaveCount(0);
  await expect(row(page, 'monday')).toBeFocused();
  await expect(row(page, 'monday')).toBeVisible();
});

test("the project's name in the new look has its folder and path once it has a file", async ({ page }) => {
  await boot(page, { newUi: true });
  const name = page.locator('.shell-project-name');
  await name.click({ button: 'right' });
  await expect(item(page, 'Copy Path')).toHaveAttribute('title', 'This project is not saved to a file yet.');
  await page.keyboard.press('Escape');
  await openRecent(page);
  await row(page, 'monday').click();
  await expect(name).toHaveText('monday');
  await name.click({ button: 'right' });
  await item(page, 'Open Folder in Explorer').click();
  await expect.poll(() => calls(page, 'reveal_in_explorer')).toEqual([{ path: MONDAY }]);
});

test("in today's look the File button has no menu of its own", async ({ page }) => {
  await boot(page);
  await page.locator('#file-menu-btn').click({ button: 'right' });
  await expect(menu(page)).toHaveCount(0);
});

test('the Menu key\'s menu on a line stays, and File with it, as the key comes up', async ({ page }) => {
  await boot(page);
  await openRecent(page);
  await row(page, 'monday').focus();
  await page.keyboard.press('ContextMenu');
  const first = item(page, 'Open Folder in Explorer');
  await expect(first).toBeFocused();
  // Windows' own event for the key, on what its key down focused.
  await first.evaluate((el) => el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 0 })));
  await expect(menu(page)).toHaveCount(1);
  await expect(first).toBeFocused();
  await expect(file(page)).toHaveClass(/open/);
  await expect(row(page, 'monday')).toBeVisible();
});
