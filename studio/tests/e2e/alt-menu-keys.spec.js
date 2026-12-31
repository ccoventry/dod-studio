// A menu opened by Alt + its letter owns the arrows (#2060): the real app
// shell, with two demos in the Studio tab's queue, whose own arrow-key handler
// would otherwise move the selection and close the menu.
import { test, expect, waitForBoot } from './fixtures.js';

const GIB = 1024 ** 3;

test.beforeEach(async ({ page }) => {
  await page.addInitScript((gib) => {
    const demo = (name, n) => ({
      name, path: `H:/added/${name}`, file_key: `${100 + n}-k${n}`,
      map_name: 'dod_anzio', is_pov: true, recorder_id: 'PLAYER_1', recorder_name: 'stealth',
      local_player_index: 1, tickrate: 100,
      streaks: [{
        player_index: 1, start_tick: 1000 * n, end_tick: 1000 * n + 500, kill_count: 3, kills: [],
        timeline_string: `streak ${n}`, source_demo: `H:/added/${name}`,
      }],
    });
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [], target_drives: [], render_export_dirs: [] }),
      calculate_export_pool_space: () => 10 * gib,
      system_memory_bytes: () => 16 * gib,
      'plugin:dialog|open': () => 'H:/added',
      scan_directory: () => ({ demos: [demo('first.dem', 1), demo('second.dem', 2)], unchanged: 0, copies: [], cancelled: false }),
      queue_match_groups: () => ({ demos: [], matches: [], split_halves: [] }),
      scan_demo_folders: () => [],
    };
  }, GIB);
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => document.querySelector('#add-folder-btn').click());
  await expect(page.locator('#master-demo-table-body tr:not(.queue-match-header)')).toHaveCount(2);
});

test('on the Studio tab, Alt + F then ArrowDown moves in File and leaves the queue selection alone', async ({ page }) => {
  await expect(page.locator('.nav-tab-btn.active')).toHaveAttribute('data-nav', 'workspace');
  const first = page.locator('#master-demo-table-body tr', { hasText: 'first.dem' });
  await first.dispatchEvent('click');
  await expect(first).toHaveClass(/table-row-selected/);

  await page.keyboard.press('Alt+f');
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  await expect(file).toHaveClass(/open/);
  await expect(page.locator('#new-session-btn')).toBeFocused();

  await page.keyboard.press('ArrowDown');
  await expect(file).toHaveClass(/open/);
  await expect(page.locator('#load-project-btn')).toBeFocused();
  await expect(first).toHaveClass(/table-row-selected/);
  await expect(page.locator('#master-demo-table-body tr', { hasText: 'second.dem' })).not.toHaveClass(/table-row-selected/);
});

for (const [how, open, before] of [
  ['picked with the keys gives the focus back to where it was before the menu', async (page) => {
    await page.locator('#add-folder-btn').focus();
    await page.keyboard.press('Alt+h');
    await page.locator('#whats-new-menu-btn').focus();
    await page.keyboard.press('Enter');
  }, 'add-folder-btn'],
  ['picked with the keys gives the focus back to Help when it was reached with Tab', async (page) => {
    await page.locator('#help-menu-btn').focus();
    await page.keyboard.press('Enter');
    await page.keyboard.press('ArrowDown');
    await page.locator('#whats-new-menu-btn').focus();
    await page.keyboard.press('Enter');
  }, 'help-menu-btn'],
  ['picked with Tab and Enter gives the focus back to Help when it was reached with Tab', async (page) => {
    await page.locator('#help-menu-btn').focus();
    await page.keyboard.press('Enter');
    const item = page.locator('#whats-new-menu-btn');
    await expect.poll(async () => {
      await page.keyboard.press('Tab');
      return item.evaluate((el) => el === document.activeElement);
    }).toBe(true);
    await page.keyboard.press('Enter');
  }, 'help-menu-btn'],
  ['opened with the mouse and closed with Esc leaves no focus ring on Help', async (page) => {
    await page.locator('#help-menu-btn').click();
    await page.locator('#whats-new-menu-btn').click();
  }, ''],
]) {
  test(`What's New ${how} (part of #2273)`, async ({ page }) => {
    await open(page);
    const modal = page.locator('#whats-new-modal');
    await expect(modal).toBeVisible();
    expect(await modal.evaluate((el) => el.contains(document.activeElement))).toBe(true);
    await page.keyboard.press('Escape');
    await expect(modal).toBeHidden();
    await expect.poll(() => page.evaluate(() => document.activeElement?.id ?? '')).toBe(before);
  });
}

test('Esc closes a menu the keys opened and leaves no focus on its hidden items', async ({ page }) => {
  await page.keyboard.press('Alt+h');
  const help = page.locator('.menu-dropdown[data-menu="help"]');
  await expect(help).toHaveClass(/open/);
  await page.keyboard.press('Escape');
  await expect(help).not.toHaveClass(/open/);
  const inMenu = await page.evaluate(() => !!document.activeElement?.closest('.menu-dropdown'));
  expect(inMenu).toBe(false);
});

test('Esc after the arrows in a menu the mouse opened leaves no focus on its hidden items', async ({ page }) => {
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  await file.locator('.menu-dropdown-btn').click();
  await expect(file).toHaveClass(/open/);
  await page.keyboard.press('ArrowDown');
  await expect(page.locator('#new-session-btn')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(file).not.toHaveClass(/open/);
  await expect(page.locator('#new-session-btn')).not.toBeFocused();
});

test('Esc on a menu the mouse opened takes the focus off File, so no focus ring is left on it (#2301)', async ({ page }) => {
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  await file.locator('.menu-dropdown-btn').click();
  await expect(file).toHaveClass(/open/);
  await page.keyboard.press('Escape');
  await expect(file).not.toHaveClass(/open/);
  await expect(file.locator('.menu-dropdown-btn')).not.toBeFocused();
});

test('Esc on a menu the mouse moved to takes the focus off the button the click left it on (#2301)', async ({ page }) => {
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  const help = page.locator('.menu-dropdown[data-menu="help"]');
  await file.locator('.menu-dropdown-btn').click();
  await help.locator('.menu-dropdown-btn').hover();
  await expect(help).toHaveClass(/open/);
  await page.keyboard.press('Escape');
  await expect(help).not.toHaveClass(/open/);
  const inMenu = await page.evaluate(() => !!document.activeElement?.closest('.menu-dropdown'));
  expect(inMenu).toBe(false);
});

test('Alt + H with File open from the mouse, then Esc, puts the focus nowhere, not back on File (#2301)', async ({ page }) => {
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  const help = page.locator('.menu-dropdown[data-menu="help"]');
  await file.locator('.menu-dropdown-btn').click();
  await page.keyboard.press('Alt+h');
  await expect(help).toHaveClass(/open/);
  await page.keyboard.press('Escape');
  await expect(help).not.toHaveClass(/open/);
  const inMenu = await page.evaluate(() => !!document.activeElement?.closest('.menu-dropdown'));
  expect(inMenu).toBe(false);
});

test('File reached with the keyboard, opened with Enter, keeps its focus ring after Esc (#2301)', async ({ page }) => {
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  const button = file.locator('.menu-dropdown-btn');
  await button.focus();
  await page.keyboard.press('Enter');
  await expect(file).toHaveClass(/open/);
  await page.keyboard.press('Escape');
  await expect(file).not.toHaveClass(/open/);
  await expect(button).toBeFocused();
  expect(await button.evaluate((el) => el.matches(':focus-visible'))).toBe(true);
});

test('File opened from the keyboard, then the mouse moving to Help, keeps File\'s focus ring after Esc (#2301)', async ({ page }) => {
  const file = page.locator('.menu-dropdown[data-menu="file"]');
  const help = page.locator('.menu-dropdown[data-menu="help"]');
  const button = file.locator('.menu-dropdown-btn');
  await button.focus();
  await page.keyboard.press('Enter');
  await expect(file).toHaveClass(/open/);
  await help.locator('.menu-dropdown-btn').hover();
  await expect(help).toHaveClass(/open/);
  await page.keyboard.press('Escape');
  await expect(help).not.toHaveClass(/open/);
  await expect(button).toBeFocused();
  expect(await button.evaluate((el) => el.matches(':focus-visible'))).toBe(true);
});

test('the mouse moving to the other menu puts the focus back where it was before the keys', async ({ page }) => {
  await page.locator('#add-folder-btn').focus();
  await page.keyboard.press('Alt+f');
  await expect(page.locator('#new-session-btn')).toBeFocused();
  const help = page.locator('.menu-dropdown[data-menu="help"]');
  await help.locator('.menu-dropdown-btn').hover();
  await expect(help).toHaveClass(/open/);
  await expect(page.locator('.menu-dropdown[data-menu="file"]')).not.toHaveClass(/open/);
  await expect(page.locator('#add-folder-btn')).toBeFocused();
  // The keys go on in the menu the mouse opened, and Esc hands the focus back again.
  await page.keyboard.press('ArrowDown');
  await expect(help.locator('.menu-dropdown-panel > .menu-dropdown-item').first()).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(help).not.toHaveClass(/open/);
  await expect(page.locator('#add-folder-btn')).toBeFocused();
});

test('Space presses no page control while the menu the mouse moved to is open', async ({ page }) => {
  await page.evaluate(() => {
    window.__addFolderClicks = 0;
    // Counted and stopped here, so no folder scan runs.
    document.querySelector('#add-folder-btn').addEventListener('click', (e) => {
      window.__addFolderClicks += 1;
      e.stopImmediatePropagation();
    }, true);
  });
  const clicks = () => page.evaluate(() => window.__addFolderClicks);
  await page.locator('#add-folder-btn').focus();
  await page.keyboard.press('Alt+f');
  const help = page.locator('.menu-dropdown[data-menu="help"]');
  await help.locator('.menu-dropdown-btn').hover();
  await expect(help).toHaveClass(/open/);
  await expect(page.locator('#add-folder-btn')).toBeFocused();
  await page.keyboard.press('Space');
  await expect(help).toHaveClass(/open/);
  expect(await clicks()).toBe(0);
  // With the menu closed Space presses the button again.
  await page.keyboard.press('Escape');
  await expect(help).not.toHaveClass(/open/);
  await expect(page.locator('#add-folder-btn')).toBeFocused();
  await page.keyboard.press('Space');
  expect(await clicks()).toBe(1);
});

test('a dialog that comes up over an open menu takes Esc, and the menu closes', async ({ page }) => {
  await page.keyboard.press('Alt+h');
  const help = page.locator('.menu-dropdown[data-menu="help"]');
  await expect(help).toHaveClass(/open/);
  const about = page.locator('#about-modal');
  await about.evaluate((el) => { el.style.display = 'flex'; });
  await page.keyboard.press('Escape');
  await expect(help).not.toHaveClass(/open/);
  // One press for both: kept by the menu, it would leave the dialog open.
  await expect(about).toBeHidden();
});
