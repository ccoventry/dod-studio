// An open menu's items are picked by their first letter (#2060): the real app
// shell, with two recent sessions in File → Open Recent unless a test says
// otherwise.
import { test, expect, waitForBoot } from './fixtures.js';

const GIB = 1024 ** 3;
const MONDAY = 'D:/projects/monday.dodstudio';
const TUESDAY = 'D:/projects/old/tuesday.dodstudio';

/** The app shell with `recent` in Open Recent. `files_exist` reports
 *  `missing` gone; with `holdCheck` its answer for the recent list waits for
 *  `window.__releaseCheck()`, as a slow drive does. */
async function boot(page, { recent = [MONDAY, TUESDAY], missing = [], holdCheck = false } = {}) {
  await page.addInitScript(({ gib, recent, missing, holdCheck }) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({
        setup_dismissed: true, pinned_folders: [], target_drives: [], render_export_dirs: [],
        recent_projects: recent,
      }),
      calculate_export_pool_space: () => 10 * gib,
      system_memory_bytes: () => 16 * gib,
      files_exist: ({ paths }) => {
        const answer = paths.map((p) => !missing.includes(p));
        if (!holdCheck || !paths.some((p) => recent.includes(p))) return answer;
        return new Promise((resolve) => { window.__releaseCheck = () => resolve(answer); });
      },
      scan_demo_folders: () => [],
      check_for_update: () => null,
    };
  }, { gib: GIB, recent, missing, holdCheck });
  await page.goto('/index.html');
  await waitForBoot(page);
}

/** Whether the first letter of `selector`'s label is underlined. */
const underlined = (page, selector) => page.evaluate((sel) => {
  const label = document.querySelector(`${sel} > .menu-label`);
  return getComputedStyle(label, '::first-letter').textDecorationLine.includes('underline');
}, selector);

test('Alt + H then A opens About, and the letters show while the keys opened the menu', async ({ page }) => {
  await boot(page);
  await page.keyboard.press('Alt+h');
  const help = page.locator('.menu-dropdown[data-menu="help"]');
  await expect(help).toHaveClass(/open/);
  expect(await underlined(page, '#about-menu-btn')).toBe(true);
  await page.keyboard.press('a');
  await expect(help).not.toHaveClass(/open/);
  await expect(page.locator('#about-modal')).toBeVisible();
});

test('a menu opened by a click takes the letters too, without underlining them', async ({ page }) => {
  await boot(page);
  await page.locator('#help-menu-btn').click();
  const help = page.locator('.menu-dropdown[data-menu="help"]');
  await expect(help).toHaveClass(/open/);
  expect(await underlined(page, '#about-menu-btn')).toBe(false);
  await page.keyboard.press('a');
  await expect(page.locator('#about-modal')).toBeVisible();
});

test('O opens Open Recent with its rows numbered, Esc goes back to File, a second Esc closes it', async ({ page }) => {
  await boot(page);
  await page.keyboard.press('Alt+f');
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  await page.keyboard.press('o');
  const rows = page.locator('#recent-projects-panel .recent-project-item');
  await expect(page.locator('#recent-projects-panel')).toBeVisible();
  await expect(rows.nth(0).locator('.recent-project-number')).toHaveText('1');
  await expect(rows.nth(1).locator('.recent-project-number')).toHaveText('2');
  await expect(rows.nth(0)).toBeFocused();

  await page.keyboard.press('Escape');
  await expect(file).toHaveClass(/open/);
  await expect(page.locator('#recent-projects-panel')).toBeHidden();
  await expect(page.locator('#recent-projects-menu')).toBeFocused();

  await page.keyboard.press('Escape');
  await expect(file).not.toHaveClass(/open/);
});

test('Right and Left at the top level switch between File and Help, wrapping round, as in Windows', async ({ page }) => {
  await boot(page);
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  const help = page.locator('.menu-dropdown[data-menu="help"]');
  await page.keyboard.press('Alt+f');
  await expect(page.locator('#new-session-btn')).toBeFocused();

  await page.keyboard.press('ArrowRight');
  await expect(help).toHaveClass(/open/);
  await expect(file).not.toHaveClass(/open/);
  await expect(page.locator('#update-check-btn')).toBeFocused();
  expect(await underlined(page, '#about-menu-btn')).toBe(true);

  await page.keyboard.press('ArrowLeft');
  await expect(file).toHaveClass(/open/);
  await expect(help).not.toHaveClass(/open/);
  await expect(page.locator('#new-session-btn')).toBeFocused();
  expect(await underlined(page, '#load-project-btn')).toBe(true);

  // Left on File wraps round to Help.
  await page.keyboard.press('ArrowLeft');
  await expect(help).toHaveClass(/open/);
  await expect(page.locator('#update-check-btn')).toBeFocused();
});

test('Right in a menu the mouse opened switches to Help, and Esc leaves no focus behind', async ({ page }) => {
  await boot(page);
  const help = page.locator('.menu-dropdown[data-menu="help"]');
  await page.locator('#file-menu-btn').click();
  await page.keyboard.press('ArrowRight');
  await expect(help).toHaveClass(/open/);
  await expect(page.locator('.menu-dropdown[data-menu="file"]')).not.toHaveClass(/open/);
  await expect(page.locator('#update-check-btn')).toBeFocused();
  expect(await underlined(page, '#about-menu-btn')).toBe(true);

  await page.keyboard.press('Escape');
  await expect(help).not.toHaveClass(/open/);
  await expect(page.locator('#update-check-btn')).not.toBeFocused();
  await expect(page.locator('#file-menu-btn')).not.toBeFocused();
});

test('Right inside Open Recent goes on to Help; Left in it still goes back to its row', async ({ page }) => {
  await boot(page);
  const submenu = page.locator('#recent-projects-panel');
  await page.keyboard.press('Alt+f');
  await page.keyboard.press('o');
  await expect(submenu).toBeVisible();
  await page.keyboard.press('ArrowLeft');
  await expect(submenu).toBeHidden();
  await expect(page.locator('#recent-projects-menu')).toBeFocused();
  await expect(page.locator('.menu-dropdown[data-menu="file"]')).toHaveClass(/open/);

  await page.keyboard.press('ArrowRight');
  await expect(submenu).toBeVisible();
  await page.keyboard.press('ArrowRight');
  await expect(page.locator('.menu-dropdown[data-menu="help"]')).toHaveClass(/open/);
  await expect(submenu).toBeHidden();
  await expect(page.locator('#update-check-btn')).toBeFocused();
});

test("a letter no item starts, and a greyed item's letter, leave the menu open and do nothing", async ({ page }) => {
  await boot(page);
  await page.keyboard.press('Alt+f');
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  await page.keyboard.press('x');
  await expect(file).toHaveClass(/open/);

  await page.locator('#load-project-btn').evaluate((b) => { b.disabled = true; });
  await page.keyboard.press('l');
  await expect(file).toHaveClass(/open/);
  const opened = await page.evaluate(() => window.__mockInvocations.some((c) => c.cmd === 'plugin:dialog|open'));
  expect(opened).toBe(false);
});

test('with no recent sessions, Alt + F, O, Enter starts no new session and leaves File open', async ({ page }) => {
  await boot(page, { recent: [] });
  await page.evaluate(() => {
    window.__newSessionClicks = 0;
    document.querySelector('#new-session-btn').addEventListener('click', () => { window.__newSessionClicks += 1; });
  });
  await page.keyboard.press('Alt+f');
  await page.keyboard.press('o');
  await expect(page.locator('#recent-projects-panel')).toBeVisible();
  await expect(page.locator('#recent-projects-menu')).toBeFocused();

  await page.keyboard.press('Enter');
  await expect(page.locator('.menu-dropdown[data-menu="file"]')).toHaveClass(/open/);
  expect(await page.evaluate(() => window.__newSessionClicks)).toBe(0);
  await expect(page.locator('#unsaved-changes-modal')).toBeHidden();
});

test("Enter on File's own button closes File, as Space does", async ({ page }) => {
  await boot(page);
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  await page.locator('#file-menu-btn').click();
  await expect(file).toHaveClass(/open/);
  await expect(page.locator('#file-menu-btn')).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(file).not.toHaveClass(/open/);
});

test('a dialog over a menu left open: Enter neither opens File again nor clicks a control behind the dialog', async ({ page }) => {
  await boot(page);
  // A page control to hold the focus before Alt + F, and click counts for it and New Session.
  await page.evaluate(() => {
    window.__clicks = { behind: 0, newSession: 0 };
    const behind = document.createElement('button');
    behind.id = 'behind-dialog-btn';
    behind.textContent = 'Behind';
    behind.addEventListener('click', () => { window.__clicks.behind += 1; });
    document.body.appendChild(behind);
    document.querySelector('#new-session-btn').addEventListener('click', () => { window.__clicks.newSession += 1; });
  });
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  const modal = page.locator('#unsaved-changes-modal');
  // As a session opened from Explorer brings up the prompt, with no click.
  const showModal = () => modal.evaluate((m) => { m.style.display = 'flex'; });

  // File opened by a click: the focus is on File's own button.
  await page.locator('#file-menu-btn').click();
  await expect(file).toHaveClass(/open/);
  await showModal();
  await page.keyboard.press('Enter');
  await expect(file).not.toHaveClass(/open/);
  await expect(page.locator('#file-menu-btn')).not.toBeFocused();
  await page.keyboard.press(' ');
  await expect(file).not.toHaveClass(/open/);
  await expect(modal).toBeVisible();

  // File opened by Alt + F from a page control: New Session has the focus.
  await modal.evaluate((m) => { m.style.display = 'none'; });
  await page.locator('#behind-dialog-btn').focus();
  await page.keyboard.press('Alt+f');
  await expect(page.locator('#new-session-btn')).toBeFocused();
  await showModal();
  await page.keyboard.press('Enter');
  await expect(file).not.toHaveClass(/open/);
  await expect(modal).toBeVisible();
  await expect(page.locator('#behind-dialog-btn')).not.toBeFocused();
  expect(await page.evaluate(() => window.__clicks)).toEqual({ behind: 0, newSession: 0 });
});

test('the mouse moving onto another File item closes a submenu the keys opened; hover alone still opens it', async ({ page }) => {
  await boot(page);
  await page.keyboard.press('Alt+f');
  await page.keyboard.press('o');
  const submenu = page.locator('#recent-projects-panel');
  await expect(submenu).toBeVisible();

  await page.locator('#save-project-btn').hover();
  await expect(submenu).toBeHidden();
  await expect(page.locator('#recent-projects-menu')).not.toHaveClass(/submenu-open/);
  // The keys go on from the item under the mouse, as in Windows.
  await expect(page.locator('#save-project-btn')).toBeFocused();

  await page.locator('#recent-projects-menu').hover();
  await expect(submenu).toBeVisible();
});

test('a row whose file is gone is dimmed when File opens from the keys, and the focused row keeps the focus', async ({ page }) => {
  await boot(page, { missing: [TUESDAY], holdCheck: true });
  await page.keyboard.press('Alt+f');
  await page.keyboard.press('o');
  const rows = page.locator('#recent-projects-panel .recent-project-item');
  await expect(rows.nth(0)).toBeFocused();
  await expect(rows.nth(1)).not.toHaveClass(/missing/);

  // The check comes back after the keys reached the list.
  await page.evaluate(() => window.__releaseCheck());
  await expect(rows.nth(1)).toHaveClass(/missing/);
  await expect(rows.nth(0)).not.toHaveClass(/missing/);
  await expect(rows.nth(0)).toBeFocused();
});

test("Help's update item keeps its letter after the update check writes its label", async ({ page }) => {
  await boot(page);
  const modal = page.locator('#update-modal');
  await page.keyboard.press('Alt+h');
  await page.keyboard.press('c');
  await expect(modal).toBeVisible();
  // A local build's check writes Check for Updates back (updater_pane.js).
  await page.locator('#check-updates-now-btn').click();
  await expect.poll(() => page.evaluate(() => window.__mockInvocations.some((c) => c.cmd === 'check_for_update'))).toBe(true);
  await page.locator('#update-modal-close-btn').click();
  await expect(modal).toBeHidden();
  await expect(page.locator('#update-check-btn > .menu-label')).toHaveText('Check for Updates');

  await page.keyboard.press('Alt+h');
  await page.keyboard.press('c');
  await expect(modal).toBeVisible();
});

test('once an update is found, Alt + H, U opens the update window', async ({ page }) => {
  await boot(page);
  // A dev build never reports one (updater_pane.js): set the label as
  // setFooterButtonState does when a check finds one.
  await page.evaluate(async () => {
    const { setMenuItemLabel } = await import('/src/app_menu.js');
    const { STRINGS } = await import('/src/strings.js');
    setMenuItemLabel(document.querySelector('#update-check-btn'), STRINGS.FOOTER.UPDATE_AVAILABLE_BUTTON);
  });
  await expect(page.locator('#update-check-btn > .menu-label')).toHaveText('Update Available');
  await page.keyboard.press('Alt+h');
  await page.keyboard.press('u');
  await expect(page.locator('#update-modal')).toBeVisible();
});
