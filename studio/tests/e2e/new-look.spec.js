// The unfinished new look (new_ui_switch.js, page_shell.js): off, and out of reach
// in an installed release; on, a sidebar that opens today's pages; off again, the
// window as it was. The real app shell, with demos in the queue.
import { test, expect, waitForBoot } from './fixtures.js';
import { makeDemos } from './sizing-data.js';

/** Boots the shell with three demos queued. `testBuild` is a debug build or one
 *  made on this PC, the only kinds with the switch. */
async function boot(page, { on = false, testBuild = true } = {}) {
  await page.addInitScript(([demos, newUi, allowed]) => {
    window.__saved = [];
    window.__mockInvokeHandlers = {
      get_settings: () => ({ pinned_folders: [], setup_dismissed: true, target_drives: [], render_export_dirs: [], new_ui: newUi }),
      save_settings: ({ settings }) => { window.__saved.push(settings.new_ui); },
      hook_dll_override_allowed: () => allowed,
      check_hlae_ffmpeg: () => ({ state: {}, can_link: false }),
      blender_status: () => ({ blender: { exe: null, scripts: false }, maps: [], styles: [] }),
      'plugin:dialog|open': () => 'H:/demos',
      scan_directory: () => ({ demos, unchanged: 0, copies: [], cancelled: false }),
      queue_match_groups: () => ({ demos: [], matches: [] }),
      scan_demo_folders: () => [],
    };
  }, [makeDemos(3), on, testBuild]);
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => document.querySelector('#add-folder-btn').click());
  await page.locator('#master-demo-table-body tr').nth(2).waitFor();
}

const sidebar = (page) => page.locator('.shell-sidebar');
const line = (page, id) => sidebar(page).locator(`.shell-item[data-page="${id}"]`);
const openConfiguration = (page) => page.locator('[data-capture-subtab="configuration"]').click();

test('an installed release has no switch and keeps today\'s look, even with it saved on', async ({ page }) => {
  await boot(page, { on: true, testBuild: false });
  await expect(page.locator('#top-navbar')).toBeVisible();
  await expect(sidebar(page)).toHaveCount(0);
  await openConfiguration(page);
  await expect(page.locator('#new-ui-row')).toBeHidden();
});

test('each line opens its page, is the one marked and names the page on top', async ({ page }) => {
  await boot(page, { on: true });
  await expect(page.locator('#top-navbar')).toBeHidden();
  await expect(page.locator('#capture-detail-subtabs')).toBeHidden();
  // Start-up saves the settings; the choice stays in every one.
  expect(await page.evaluate(() => window.__saved)).not.toContain(false);
  const pages = [
    ['clips', 'Clips', '#render-studio-panel'],
    ['blender', 'Blender', '#pane-blender'],
    ['players', 'Players and sprays', '#tab-players'],
    // From Players: Settings opens on a tab of its own.
    ['settings', 'Settings', '#tab-path-routing'],
    ['hd-textures', 'HD textures', '#pane-hd-textures'],
    ['analyzer', 'Analyzer', '#pane-demo-analyzer'],
    ['auditor', 'Auditor', '#pane-demo-auditor'],
    ['overviews', 'Overviews', '#pane-overviews'],
    ['demos', 'Demos', '#pane-workspace'],
  ];
  for (const [id, title, panel] of pages) {
    await line(page, id).click();
    await expect(page.locator('.shell-title')).toHaveText(title);
    await expect(page.locator(panel)).toBeVisible();
    await expect(sidebar(page).locator('[aria-current="page"]')).toHaveCount(1);
    await expect(line(page, id)).toHaveAttribute('aria-current', 'page');
  }
  // The one page with nothing to open yet says so.
  await expect(line(page, 'map-lighting')).toBeDisabled();
  await expect(line(page, 'map-lighting')).toHaveAttribute('title', /isn't built yet/);
});

test('the sidebar follows a page something else opened', async ({ page }) => {
  await boot(page, { on: true });
  // Any of Studio's own jumps presses today's (hidden) tab, as this does.
  await page.evaluate(() => document.querySelector('.nav-tab-btn[data-nav="demo-analyzer"]').click());
  await expect(line(page, 'analyzer')).toHaveAttribute('aria-current', 'page');
  await expect(page.locator('.shell-title')).toHaveText('Analyzer');
});

test('the project card names the project, counts it and opens the File menu', async ({ page }) => {
  await boot(page, { on: true });
  const card = sidebar(page).locator('#file-menu-btn');
  await expect(card.locator('.shell-project-name')).toHaveText('Untitled project');
  await expect(card.locator('.shell-project-counts')).toHaveText(/3 demos$/);
  await expect(line(page, 'demos').locator('.shell-item-count')).toHaveText('3');
  await card.click();
  await expect(page.locator('#new-session-btn')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('#new-session-btn')).toBeHidden();
  // The menu keys still find both menus where they now are.
  await page.keyboard.press('Alt+h');
  await expect(sidebar(page).locator('.menu-dropdown[data-menu="help"]')).toHaveClass(/open/);
});

test('switching it on and off again saves each and leaves the window as it was', async ({ page }) => {
  await boot(page);
  await openConfiguration(page);
  const app = () => page.evaluate(() => document.querySelector('#app-container').outerHTML);
  const before = await app();
  const toggle = page.locator('#new-ui-row .setting-switch');
  await page.evaluate(() => { window.__saved = []; });
  await toggle.click();
  await expect(page.locator('.shell-title')).toHaveText('Settings');
  await expect(page.locator('#top-navbar')).toBeHidden();
  await toggle.click();
  await expect(sidebar(page)).toHaveCount(0);
  await expect(page.locator('#top-navbar')).toBeVisible();
  expect(await app()).toBe(before);
  await expect.poll(() => page.evaluate(() => window.__saved)).toEqual([true, false]);
});

test('a narrow window keeps the sidebar to its icons, and both panes of Demos in reach', async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 700 });
  await boot(page, { on: true });
  expect((await sidebar(page).boundingBox()).width).toBeLessThan(70);
  await expect(line(page, 'clips').locator('.shell-item-label')).toBeHidden();
  // The label is the tooltip then.
  await expect(line(page, 'clips')).toHaveAttribute('title', 'Clips');
  const detail = await page.locator('#detail-pane').boundingBox();
  expect(detail.x + detail.width).toBeLessThanOrEqual(1000);
});
