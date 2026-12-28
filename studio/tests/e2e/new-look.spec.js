// The unfinished new look (new_ui_switch.js, page_shell.js): off, and out of reach
// in an installed release; on, a sidebar that opens today's pages; off again, the
// window as it was. The real app shell, with demos in the queue.
import { test, expect, waitForBoot } from './fixtures.js';
import { makeDemos } from './sizing-data.js';

/** Boots the shell with three demos queued. `testBuild` is a debug build or one
 *  made on this PC, the only kinds with the switch. */
async function boot(page, { on = false, testBuild = true, settings = {} } = {}) {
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
  }, [makeDemos(3), on, testBuild, settings]);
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
  await expect(card.locator('.shell-project-line')).toHaveText(/3 demos$/);
  await expect(line(page, 'demos').locator('.shell-item-count')).toHaveText('3');
  await card.click();
  await expect(page.locator('#new-session-btn')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('#new-session-btn')).toBeHidden();
  // The menu keys still find both menus where they now are.
  await page.keyboard.press('Alt+f');
  await expect(page.locator('#new-session-btn')).toBeFocused();
  await page.keyboard.press('Escape');
  await page.keyboard.press('Alt+h');
  await expect(sidebar(page).locator('.menu-dropdown[data-menu="help"]')).toHaveClass(/open/);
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

test('Settings comes back to the tab it was on, after Players too', async ({ page }) => {
  await boot(page, { on: true });
  await line(page, 'settings').click();
  await page.locator('.config-tab-btn[data-tab="tab-timing-options"]').click();
  await line(page, 'players').click();
  await expect(page.locator('#tab-players')).toBeVisible();
  await line(page, 'settings').click();
  await expect(page.locator('#tab-timing-options')).toBeVisible();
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

test('at the smallest window every part of Demos scrolls into view, and the Analyzer shows every tab', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  await boot(page, { on: true });
  await page.locator('#master-demo-table-body tr').first().click();
  const launch = page.locator('#btn-launch-standalone-game');
  await page.locator('#main-content-split').hover({ position: { x: 10, y: 10 } });
  await page.mouse.wheel(400, 0);
  await expect(launch).toBeInViewport({ ratio: 1 });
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

for (const width of [800, 1200, 1440, 1920]) {
  test(`the queue shows whole file names and every column beside the sidebar, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await boot(page, { on: true });
    // A usual name: the date, the event and the map.
    await page.evaluate(() => document.querySelectorAll('#master-demo-table-body td:nth-child(2) > span:first-child')
      .forEach((name) => { name.textContent = '2026-09-28_scrim_avalanche.dem'; }));
    const wrapper = page.locator('#pane-workspace .table-wrapper');
    expect(await wrapper.evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
    const cut = await page.locator('#master-demo-table :is(th, td), #master-demo-table-body td:nth-child(2) > span:first-child')
      .evaluateAll((els) => els.filter((el) => el.scrollWidth > el.clientWidth).map((el) => el.textContent.trim()));
    expect(cut).toEqual([]);
    if (width < 1920) {
      const rows = page.locator('#master-demo-table-body tr:not(.queue-totals-row)');
      expect((await rows.first().boundingBox()).height).toBeLessThanOrEqual(52);
    }
    // Each header sits over its column.
    const centre = (box) => box.x + box.width / 2;
    const row = page.locator('#master-demo-table-body tr:not(.queue-totals-row)').first();
    for (let column = 3; column <= 7; column++) {
      const header = await page.locator(`#master-demo-table th:nth-child(${column})`).boundingBox();
      const cell = await row.locator(`td:nth-child(${column})`).boundingBox();
      expect(Math.abs(centre(header) - centre(cell))).toBeLessThan(1);
    }
  });
}

for (const width of [800, 1280]) {
  test(`big counts in the queue keep apart, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await boot(page, { on: true });
    const overlaps = await page.evaluate(() => {
      const rows = [...document.querySelectorAll('#master-demo-table tr:not([hidden])')];
      const counts = [['40', '25', '40/25/310', '310/20/15/30'], ['2400', '1300', '2400/120/80', '1300/400/300/160']];
      rows.slice(1).forEach((row, i) => counts[i % 2].forEach((text, c) => { row.cells[c + 2].textContent = text; }));
      const span = (cell) => {
        const range = document.createRange();
        range.selectNodeContents(cell);
        return range.getBoundingClientRect();
      };
      return rows.flatMap((row) => [...row.cells].slice(2, -1)
        .filter((cell) => span(cell).right > span(cell.nextElementSibling).left && span(cell.nextElementSibling).width > 0)
        .map((cell) => cell.textContent));
    });
    expect(overlaps).toEqual([]);
  });
}

test('a search that matches no demo leaves no totals row behind', async ({ page }) => {
  await boot(page, { on: true });
  const totals = page.locator('#master-totals-row');
  await expect(totals).toBeVisible();
  await page.locator('#demo-search-input').fill('nosuchdemo');
  await expect(totals).toBeHidden();
});

test('a long group heading in the queue wraps and widens nothing', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await boot(page, { on: true });
  await page.locator('#master-group-by-select').selectOption({ label: 'Folder' });
  const label = page.locator('#master-demo-table .queue-match-header span').first();
  const wrapper = page.locator('#pane-workspace .table-wrapper');
  for (const folder of ['a long folder name/', 'a_long_folder_name_']) {
    await label.evaluate((el, text) => { el.textContent = text; }, `D:/demos/${folder.repeat(5)}`);
    expect(await wrapper.evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
  }
});

for (const width of [800, 1280, 1920]) {
  test(`the tracked marker follows the file's name, a cut one too, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await boot(page, { on: true });
    // Demos with the marker alone: the fixture's second one has every badge.
    const cells = page.locator('#master-demo-table-body td.queue-name-cell:has(> :nth-child(2):last-child svg)');
    await expect(cells.nth(1)).toBeVisible();
    await cells.evaluateAll(([usual, long]) => {
      usual.firstElementChild.textContent = '2026-09-28_scrim_kalt.dem';
      long.firstElementChild.textContent = `2026-09-28_${'a_long_event_'.repeat(9)}kalt.dem`;
    });
    for (const cell of [cells.nth(0), cells.nth(1)]) {
      const [name, marker] = [await cell.locator('> span').first().boundingBox(), await cell.locator('svg').boundingBox()];
      // From the end of the letters: a name's box can be wider than its text.
      const text = await cell.evaluate((el) => {
        const range = document.createRange();
        range.selectNodeContents(el.firstElementChild);
        return range.getBoundingClientRect().right;
      });
      const gap = marker.x - Math.min(text, name.x + name.width);
      expect(gap).toBeGreaterThanOrEqual(4);
      expect(gap).toBeLessThanOrEqual(8);
      expect(Math.abs((marker.y + marker.height / 2) - (name.y + name.height / 2))).toBeLessThan(2);
    }
  });
}
