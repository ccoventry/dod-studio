// The unfinished new look (new_ui_switch.js, page_shell.js): off, and out of reach
// in an installed release; on, a sidebar that opens today's pages; off again, the
// window as it was. The real app shell, with demos in the queue. Its Demos list is
// new-demos-list.spec.js's.
import { test, expect, waitForBoot } from './fixtures.js';
import { makeDemos } from './sizing-data.js';

/** Boots the shell with demos queued, three unless told (many come without
 *  highlights, to be drawn sooner). `testBuild` is a debug build or one
 *  made on this PC, the only kinds with the switch. */
async function boot(page, { on = false, testBuild = true, settings = {}, count = 3 } = {}) {
  await page.addInitScript(([demos, newUi, allowed, more]) => {
    window.__saved = [];
    window.__launches = [];
    window.__mockInvokeHandlers = {
      get_settings: () => ({ pinned_folders: [], setup_dismissed: true, target_drives: [], render_export_dirs: [], new_ui: newUi, ...more }),
      save_settings: ({ settings }) => { window.__saved.push(settings.new_ui); },
      hook_dll_override_allowed: () => allowed,
      check_hlae_ffmpeg: () => ({ state: {}, can_link: false }),
      blender_status: () => ({ blender: { exe: null, scripts: false }, maps: [], styles: [] }),
      'plugin:dialog|open': () => 'H:/demos',
      scan_directory: () => ({ demos, unchanged: 0, copies: [], cancelled: false }),
      queue_match_groups: () => ({ demos: [], matches: [] }),
      scan_demo_folders: () => [],
      check_engine_processes: () => false,
      steam_state: () => 'ready',
      // Held open until the test lets it go.
      launch_standalone_game: () => new Promise((resolve) => { window.__launches.push(resolve); }),
    };
  }, [count > 3 ? makeDemos(count).map((demo) => ({ ...demo, streaks: [] })) : makeDemos(3), on, testBuild, settings]);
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
    // From Players, one of Configuration's tabs, back to the page that took the others.
    ['settings', 'Settings', '.settings-page'],
    ['help', 'Help', '.help-page'],
    ['hd-textures', 'HD textures', '#pane-hd-textures'],
    ['analyzer', 'Analyzer', '#pane-demo-analyzer'],
    ['auditor', 'Auditor', '#pane-demo-auditor'],
    ['overviews', 'Overviews', '#pane-overviews'],
    ['commands', 'Commands', '#pane-commands'],
    ['demos', 'Demos', '#pane-workspace'],
  ];
  for (const [id, title, panel] of pages) {
    await line(page, id).click();
    await expect(page.locator('.shell-title')).toHaveText(title);
    await expect(page.locator(panel)).toBeVisible();
    await expect(sidebar(page).locator('[aria-current="page"]')).toHaveCount(1);
    await expect(line(page, id)).toHaveAttribute('aria-current', 'page');
  }
  // All listed, under two names, and none that can't be opened.
  await expect(sidebar(page).locator('.shell-group')).toHaveText(['Studio', 'Tools']);
  // A top tab that no group names comes after these.
  const labels = await sidebar(page).locator('.shell-nav .shell-item-label').allTextContents();
  expect(labels.slice(0, 8)).toEqual([
    'Demos', 'Clips', 'Blender', 'Players and sprays', 'HD textures', 'Analyzer', 'Auditor', 'Overviews',
  ]);
  for (const item of await sidebar(page).locator('.shell-nav .shell-item').all()) await expect(item).toBeEnabled();
});

test('a bar that fills or slides stands out on a page that isn\'t redrawn', async ({ page }) => {
  await boot(page, { on: true });
  await line(page, 'auditor').click();
  const bar = page.locator('#audit-progress');
  await bar.evaluate((el) => {
    el.hidden = false;
    el.firstElementChild.style.width = '40%';
    // One of the browser's own, as the map downloads have, with no size yet.
    el.insertAdjacentHTML('afterend', '<progress id="sliding"></progress>');
  });
  await expect(bar).toHaveCSS('background-color', 'rgb(26, 43, 38)');
  await expect(bar.locator('.progress-bar-fill')).toHaveCSS('background-color', 'rgb(229, 239, 234)');
  await expect(page.locator('#sliding')).toHaveCSS('animation-name', 'progress-indeterminate-behind');
  await page.locator('#sliding').evaluate((el) => { el.value = 0.5; });
  await expect(page.locator('#sliding')).toHaveCSS('animation-name', 'none');
});

test('the update window has one main button, also with both of its own there', async ({ page }) => {
  await boot(page, { on: true });
  await page.evaluate(() => { document.querySelector('#update-modal').style.display = 'flex'; });
  const [install, restart] = [page.locator('#download-install-update-btn'), page.locator('#restart-to-apply-btn')];
  const show = (button) => button.evaluate((el) => { el.style.display = 'inline-block'; });
  await show(install);
  await expect(install).toHaveCSS('background-color', 'rgb(46, 125, 91)');
  await show(restart);
  await expect(restart).toHaveCSS('background-color', 'rgb(46, 125, 91)');
  await expect(install).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
});

test('a main button shows the keyboard where it is on a page that isn\'t redrawn, and can be read when it can\'t be pressed', async ({ page }) => {
  await boot(page, { on: true });
  await line(page, 'auditor').click();
  const start = page.locator('#run-audit-btn');
  await expect(start).toBeDisabled();
  await expect(start).toHaveCSS('opacity', '1');
  await expect(start).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
  await start.evaluate((button) => { button.disabled = false; });
  await expect(start).toHaveCSS('background-color', 'rgb(46, 125, 91)');
  await page.keyboard.press('Shift');
  await start.focus();
  await expect(start).toHaveCSS('outline', 'rgb(229, 239, 234) solid 2px');
});

test('big counts have commas, on the Demos line and on the project card (part of #2273)', async ({ page }) => {
  await boot(page, { on: true, count: 1001 });
  await expect(line(page, 'demos').locator('.shell-item-count')).toHaveText('1,001');
  await expect(sidebar(page).locator('.shell-project-line')).toHaveText(/1,001 demos$/);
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
  await expect(card.locator('.shell-project-line')).toHaveText(/3 demos$/);
  await expect(line(page, 'demos').locator('.shell-item-count')).toHaveText('3');
  await card.click();
  await expect(page.locator('#new-session-btn')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('#new-session-btn')).toBeHidden();
  // The menu keys still find the menu where it now is.
  await page.keyboard.press('Alt+f');
  await expect(page.locator('#new-session-btn')).toBeFocused();
  await page.keyboard.press('Escape');
  // Help is a page here (new-settings-pages.spec.js).
  await page.keyboard.press('Alt+h');
  await expect(page.locator('.shell-title')).toHaveText('Help');
});

test('the card says when a newer DoD Studio saved the project', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 800 });
  await boot(page, { on: true });
  await page.evaluate(() => {
    Object.assign(window.__mockInvokeHandlers, {
      'plugin:dialog|open': () => 'D:/projects/WSOD 25.dodstudio',
      load_project_session: () => JSON.stringify({ version: '9.0.0', schema: 9, saveNeeds: 9, scanPaths: [], demos: [], takeIndex: {} }),
    });
    document.querySelector('#load-project-btn').click();
  });
  // The demos boot() queued are unsaved work.
  await page.locator('#unsaved-changes-discard-btn').click();
  const card = sidebar(page).locator('#file-menu-btn');
  await expect(card.locator('.shell-project-name')).toHaveText('WSOD 25');
  await expect(card.locator('.shell-project-line')).toHaveText('Made with a newer DoD Studio');
  await expect(card).toHaveAttribute('title', /Save makes a copy instead/);
  // Whole at the default window size, and marked where only the badge shows.
  expect(await card.locator('.shell-project-line').evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
  await page.setViewportSize({ width: 1000, height: 800 });
  await expect(card.locator('.shell-badge')).not.toHaveCSS('box-shadow', 'none');
});

test('Open the game starts it from any page and says so until it is up', async ({ page }) => {
  await boot(page, { on: true });
  await line(page, 'analyzer').click();
  const game = sidebar(page).locator('[data-action="open-game"]');
  await game.click();
  await expect(game).toBeDisabled();
  await expect(game).toHaveText('Launching…');
  expect(await page.evaluate(() => window.__launches.length)).toBe(1);
  await page.evaluate(() => window.__launches[0]());
  await expect(game).toBeEnabled();
  await expect(game).toHaveText('Open the game');
});

for (const width of [1280, 1000]) {
  test(`an update that is ready shows in the sidebar, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await boot(page, { on: true });
    await page.evaluate(() => window.__mockEmit('update_ready', null));
    const update = sidebar(page).locator('#update-chip');
    await expect(update).toBeVisible();
    await update.click();
    await expect(page.locator('#update-modal')).toBeVisible();
  });
}

test('switching it on and off again saves each and leaves the window as it was', async ({ page }) => {
  await boot(page);
  await openConfiguration(page);
  // The HLTV box lists its players once it is opened, or once the new look draws the list.
  await page.evaluate(() => document.querySelector('#review-hltv-select').dispatchEvent(new Event('focus')));
  const app = () => page.evaluate(() => document.querySelector('#app-container').outerHTML);
  const before = await app();
  const toggle = page.locator('#new-ui-row .setting-switch');
  await page.evaluate(() => { window.__saved = []; });
  await toggle.click();
  await expect(page.locator('.shell-title')).toHaveText('Settings');
  await expect(page.locator('#top-navbar')).toBeHidden();
  // Collapsed too, it leaves nothing on the page, and is so again the next time.
  await sidebar(page).locator('[data-action="sidebar-width"]').click();
  await expect(page.locator('html')).toHaveClass(/shell-thin/);
  await toggle.click();
  await expect(sidebar(page)).toHaveCount(0);
  await expect(page.locator('html')).not.toHaveClass(/shell-thin/);
  await expect(page.locator('#top-navbar')).toBeVisible();
  expect(await app()).toBe(before);
  await expect.poll(() => page.evaluate(() => window.__saved)).toEqual([true, false]);
  await toggle.click();
  await expect(page.locator('html')).toHaveClass(/shell-thin/);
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

test('the sidebar collapses to its icons and opens again, also from the keyboard, and stays so the next time', async ({ page }) => {
  await page.setViewportSize({ width: 1400, height: 800 });
  await boot(page, { on: true });
  const width = async () => (await sidebar(page).boundingBox()).width;
  const toggle = sidebar(page).locator('[data-action="sidebar-width"]');
  const label = line(page, 'clips').locator('.shell-item-label');
  expect(await width()).toBe(232);
  await toggle.click();
  expect(await width()).toBe(58);
  await expect(label).toBeHidden();
  await expect(line(page, 'clips')).toHaveAttribute('title', 'Clips');
  await expect(toggle).toHaveAccessibleName('Expand sidebar');
  await expect(toggle).toHaveAttribute('title', 'Expand sidebar');
  // The page takes the room.
  expect((await page.locator('#main-content-split').boundingBox()).x).toBe(58);

  await page.reload();
  await waitForBoot(page);
  await expect(toggle).toHaveAccessibleName('Expand sidebar');
  expect(await width()).toBe(58);
  await toggle.focus();
  await page.keyboard.press('Enter');
  expect(await width()).toBe(232);
  await expect(label).toBeVisible();
  await expect(toggle).toBeFocused();
  await expect(toggle).toHaveAccessibleName('Collapse sidebar');
});

test('a narrow window has no line to open the sidebar, and a wide one gives back the width chosen', async ({ page }) => {
  await page.setViewportSize({ width: 1150, height: 800 });
  await boot(page, { on: true });
  const toggle = sidebar(page).locator('[data-action="sidebar-width"]');
  const width = async () => (await sidebar(page).boundingBox()).width;
  await expect(toggle).toBeHidden();
  expect(await width()).toBe(58);
  await page.setViewportSize({ width: 1151, height: 800 });
  await expect(toggle).toBeVisible();
  expect(await width()).toBe(232);
  await toggle.click();
  await page.setViewportSize({ width: 1000, height: 800 });
  await expect(toggle).toBeHidden();
  await expect(line(page, 'settings')).toBeFocused();
  await page.setViewportSize({ width: 1400, height: 800 });
  await expect(toggle).toBeVisible();
  expect(await width()).toBe(58);
});

test('at the smallest window both sides of Demos fit, and the Analyzer shows every tab', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await boot(page, { on: true });
  await page.locator('#master-demo-table-body tr').first().click();
  const detail = await page.locator('#detail-pane').boundingBox();
  expect(detail.x + detail.width).toBeLessThanOrEqual(800);
  await line(page, 'analyzer').click();
  for (const tab of await page.locator('#pane-demo-analyzer .analyzer-subtab-btn').all()) {
    if (await tab.isVisible()) await expect(tab).toBeInViewport({ ratio: 1 });
  }
});

test('in a low window every page has its line in view, the open one always', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 600 });
  await boot(page, { on: true });
  await expect(line(page, 'demos')).toBeInViewport({ ratio: 0.9 });
  await expect(line(page, 'overviews')).toBeInViewport({ ratio: 0.9 });
  await expect(sidebar(page).locator('[data-action="sidebar-width"]')).toBeInViewport({ ratio: 0.9 });
  // Lower than the window can go, so the list has to scroll.
  await page.setViewportSize({ width: 1200, height: 420 });
  await expect(line(page, 'overviews')).not.toBeInViewport({ ratio: 0.9 });
  await page.evaluate(() => document.querySelector('.nav-tab-btn[data-nav="overviews"]').click());
  await expect(line(page, 'overviews')).toBeInViewport({ ratio: 0.9 });
});

/** Drags the Explorer's edge as far right as it goes; its width then. */
async function widestExplorer(page) {
  const handle = await page.locator('#analyzer-explorer-resize-handle').boundingBox();
  await page.mouse.move(handle.x + handle.width / 2, handle.y + 200);
  await page.mouse.down();
  await page.mouse.move(1190, handle.y + 200, { steps: 5 });
  await page.mouse.up();
  return (await page.locator('#analyzer-explorer-sidebar').boundingBox()).width;
}
const analyzerWidth = async (page) => (await page.locator('.analyzer-main-column').boundingBox()).width;

test('the Explorer leaves the Analyzer its room, dragged or saved wide in today\'s look', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 800 });
  await boot(page, { on: true, settings: { analyzer_explorer_width: 690 } });
  await line(page, 'analyzer').click();
  expect(await analyzerWidth(page)).toBeGreaterThanOrEqual(450);
  const widest = await widestExplorer(page);
  expect(await analyzerWidth(page)).toBeGreaterThanOrEqual(450);
  // The drag saves the width it shows, so dragging back moves it at once.
  expect(await page.locator('#analyzer-explorer-sidebar').evaluate((el) => el.style.width)).toBe(`${widest}px`);
});

test('today\'s look keeps the Explorer\'s limit at 500px short of the window', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 800 });
  await boot(page);
  await page.locator('.nav-tab-btn[data-nav="demo-analyzer"]').click();
  expect(await widestExplorer(page)).toBe(700);
});

test('a command that names a place of Configuration names the new look\'s', async ({ page }) => {
  await boot(page, { on: true });
  await line(page, 'commands').click();
  await page.locator('#commands-list .cp-row[title="ds_player_overrides"]').click();
  await expect(page.locator('#commands-page .cp-what')).toContainText('(Players and sprays)');
});
