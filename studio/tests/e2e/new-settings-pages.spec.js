// The unfinished new look's Settings, Setup and Help pages (settings_page.js,
// setup_page.js, help_page.js): every setting of today's Configuration is on the one
// page and does what it does there, Studio's own jumps land on it, and with the look off
// again each control is back where it was. The real app shell over mocked IPC.
import { test, expect } from './fixtures.js';
import { NEW_LOOK_SETTINGS, bootNewLook } from './new-settings-pages-data.js';

const line = (page, id) => page.locator(`.shell-item[data-page="${id}"]`);
const row = (page, id) => page.locator(`.settings-page .page-row[data-row="${id}"]`);
const section = (page, id) => page.locator(`.page-card[data-section="${id}"]`);
const read = (page) => page.locator('.settings-nav-link[aria-current]');
const title = (page) => page.locator('.shell-title');

async function openSettings(page, options) {
  await bootNewLook(page, options);
  await line(page, 'settings').click();
  await expect(section(page, 'game')).toBeVisible();
}

test('Settings holds every control of today\'s Configuration but Players', async ({ page }) => {
  await openSettings(page);
  await expect(title(page)).toHaveText('Settings');
  await expect(page.locator('.config-tabs-nav')).toBeHidden();
  const lost = await page.evaluate(() => [...document.querySelectorAll('.config-tab-content:not(#tab-players) :is(input, select, button, textarea)')]
    .filter((control) => !control.closest('.settings-page'))
    .map((control) => control.id || control.outerHTML.slice(0, 120)));
  expect(lost).toEqual([]);
  // The three update settings came from the update window, two items from the Help menu.
  for (const id of ['#config-update-channel', '#config-auto-check-updates', '#config-notify-updates', '#update-check-btn', '#view-logs-btn']) {
    await expect(section(page, 'app').locator(id)).toHaveCount(1);
  }
});

test('every row has a name, and a field\'s name belongs to its field', async ({ page }) => {
  await openSettings(page);
  const problems = await page.evaluate(() => [...document.querySelectorAll('.settings-page .page-row:not(.page-row-wide)')].flatMap((r) => {
    const name = r.querySelector('.page-row-label');
    if (!name?.textContent.trim()) return [`${r.dataset.row}: no name`];
    if (name.tagName !== 'LABEL') return r.getAttribute('role') === 'group' ? [] : [`${r.dataset.row}: no field and no group`];
    return r.contains(name.control) ? [] : [`${r.dataset.row}: names no field of its own`];
  }));
  expect(problems).toEqual([]);
});

test('a setting changed here is saved as it is in today\'s tabs', async ({ page }) => {
  await openSettings(page);
  const saved = (key) => page.evaluate((k) => window.__saved.at(-1)?.[k], key);
  await row(page, 'startLead').locator('input').fill('3');
  await row(page, 'startLead').locator('input').blur();
  await expect.poll(() => saved('record_start_lead')).toBe(3);
  await page.getByLabel('Clear old logs automatically').click();
  await expect.poll(() => saved('auto_clear_logs')).toBe(true);
  await row(page, 'updates').locator('select').selectOption('experimental');
  await expect.poll(() => saved('update_channel')).toBe('experimental');
});

test('a row comes and goes with the setting it belongs to', async ({ page }) => {
  await openSettings(page, { settings: { capture_mode: 'frame_sequence' } });
  const mode = row(page, 'captureMode').locator('select');
  await expect(row(page, 'captureCodec')).toBeHidden();
  await expect(section(page, 'obs')).toContainText('Nothing to set up while you capture with something else');
  await expect(row(page, 'obsPath')).toBeHidden();
  await mode.selectOption('direct_to_video');
  await expect(row(page, 'captureCodec')).toBeVisible();
  await mode.selectOption('obs');
  await expect(row(page, 'obsPath')).toBeVisible();
  await expect(row(page, 'frameRate')).toBeHidden();
  await mode.selectOption('agr');
  await expect(row(page, 'frameRate').locator('#config-agr-fps')).toBeVisible();
  await expect(row(page, 'frameRate').locator('#config-capture-fps')).toBeHidden();
});

test('a field\'s error shows on its row, and is on the field\'s own line again with the look off', async ({ page }) => {
  // With a highlight ticked and no HLAE, Start Capture's reason is on the field.
  await bootNewLook(page, { settings: { hlae_path: '' }, demos: 1 });
  await page.locator('#master-demo-table-body tr').first().click();
  await page.locator('#detail-streaks-list .streak-select-cb').first().check();
  await line(page, 'settings').click();
  const error = row(page, 'hlae').locator('.field-error-line');
  await expect(error).toBeVisible();
  const text = await error.textContent();
  expect(text.trim()).not.toBe('');
  await row(page, 'newLook').locator('.setting-switch').click();
  await expect(page.locator('.settings-page')).toHaveCount(0);
  await expect(page.locator('#tab-path-routing .input-row:has(#hlae-path-input) + .field-error-line')).toHaveText(text);
});

test('the section list goes to a section and marks the one being read', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await openSettings(page);
  await expect(read(page)).toHaveText('Game');
  for (const [id, name] of [['length', 'Clip length'], ['names', 'Clip names'], ['advanced', 'Advanced'], ['files', 'Where files go']]) {
    await page.locator(`.settings-nav-link[data-section="${id}"]`).click();
    await expect(section(page, id).locator('.page-card-title')).toBeInViewport();
    await expect(read(page)).toHaveText(name);
  }
  // The list stays beside whatever is being read.
  await expect(page.locator('.settings-nav')).toBeInViewport({ ratio: 1 });
});

test('Studio\'s own jumps to a setting land on it, from any page', async ({ page }) => {
  await openSettings(page, { demos: 1 });
  await line(page, 'demos').click();
  // The line over Start Capture Batch: each part opens its setting.
  await page.locator('#capture-summary-strip [data-part="mode"]').click();
  await expect(title(page)).toHaveText('Settings');
  await expect(page.locator('#config-capture-mode')).toBeFocused();
  await expect(page.locator('#config-capture-mode')).toBeInViewport();
});

test('Settings is where it was after another page, Players too', async ({ page }) => {
  await openSettings(page);
  await page.locator('.settings-nav-link[data-section="render"]').click();
  const top = () => section(page, 'render').evaluate((el) => Math.round(el.getBoundingClientRect().top));
  const before = await top();
  for (const other of ['players', 'analyzer']) {
    await line(page, other).click();
    await expect(section(page, 'render')).toBeHidden();
    await line(page, 'settings').click();
    await expect(section(page, 'render')).toBeVisible();
    expect(Math.abs(await top() - before)).toBeLessThanOrEqual(2);
  }
});

for (const width of [800, 1000, 1200, 1440, 1920]) {
  test(`Settings fits, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    for (const mode of ['obs', 'direct_to_video']) {
      await openSettings(page, { settings: { capture_mode: mode } });
      const scroller = page.locator('#pane-details-config');
      expect(await scroller.evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
      const outside = await page.evaluate(() => [...document.querySelectorAll('.settings-page .page-card')].flatMap((card) => {
        const right = card.getBoundingClientRect().right;
        return [...card.querySelectorAll('*')]
          .filter((n) => n.getClientRects().length && getComputedStyle(n).position !== 'absolute' && n.getBoundingClientRect().right > right + 0.5)
          .map((n) => n.id || n.className);
      }));
      expect(outside).toEqual([]);
      // No label or button is cut short.
      const cut = await page.locator('.settings-page :is(.page-row-label, .settings-nav-link, button)')
        .evaluateAll((els) => els.filter((el) => el.scrollWidth > el.clientWidth + 1 && el.clientWidth).map((el) => el.textContent.trim()));
      expect(cut).toEqual([]);
    }
  });
}

test('Help is a page: what the Help menu holds, by its line or Alt + H', async ({ page }) => {
  await bootNewLook(page);
  await page.keyboard.press('Alt+h');
  await expect(title(page)).toHaveText('Help');
  await expect(line(page, 'help')).toHaveAttribute('aria-current', 'page');
  await expect(page.locator('.help-page .page-row-label')).toHaveText([
    'Set up DoD Studio', "What's new", 'Report a problem or suggest something', 'About DoD Studio',
  ]);
  for (const [id, modal] of [['whats-new', '#whats-new-modal'], ['report', '#report-modal'], ['about', '#about-modal']]) {
    await page.locator(`.help-page .page-row[data-row="${id}"] button`).click();
    await expect(page.locator(modal)).toBeVisible();
    await page.locator(`${modal} button:text-is("Close")`).click();
    await expect(page.locator(modal)).toBeHidden();
  }
  // Another page, the one beneath too, takes its place.
  await line(page, 'demos').click();
  await expect(title(page)).not.toHaveText('Help');
  await expect(page.locator('#pane-workspace')).toBeVisible();
  await expect(page.locator('.help-page')).toBeHidden();
  await line(page, 'help').click();
  await page.locator('.help-moved button').click();
  await expect(title(page)).toHaveText('Settings');
  await expect(page.locator('#update-check-btn')).toBeFocused();
});

test('the arrows in the File menu stay in it, with Help a page', async ({ page }) => {
  await bootNewLook(page);
  await page.keyboard.press('Alt+f');
  await page.keyboard.press('ArrowRight');
  await expect(page.locator('#new-session-btn')).toBeVisible();
  await expect(page.locator('.help-page')).toBeHidden();
});

test('Setup is a page, its steps listed with what each one found', async ({ page }) => {
  await bootNewLook(page);
  await line(page, 'help').click();
  await page.locator('.help-page .page-row[data-row="setup"] button').click();
  await expect(title(page)).toHaveText('Set up DoD Studio');
  await expect(page.locator('#setup-modal')).toBeHidden();
  const steps = page.locator('.setup-page-step');
  await expect(steps).toHaveCount(6);
  await expect(steps.nth(1)).toContainText('D:/HLAE/HLAE.exe');
  await steps.nth(1).click();
  await expect(steps.nth(1)).toHaveAttribute('aria-current', 'step');
  await expect(steps.nth(1)).toBeFocused();
  await expect(page.locator('#setup-step-title')).toHaveText('2. Point DoD Studio at HLAE');
  await page.locator('#setup-next-btn').click();
  await expect(steps.nth(2)).toHaveAttribute('aria-current', 'step');
  // Another page closes it, and Skip goes back to the page it covered.
  await line(page, 'analyzer').click();
  await expect(title(page)).toHaveText('Analyzer');
  await page.evaluate(() => document.querySelector('#setup-menu-btn').click());
  await expect(title(page)).toHaveText('Set up DoD Studio');
  await page.locator('#setup-skip-btn').click();
  await expect(title(page)).toHaveText('Analyzer');
});

test('a first start opens Setup as a page', async ({ page }) => {
  await bootNewLook(page, { settings: { setup_dismissed: false, hl_path: '', hlae_path: '', target_drives: [] }, demos: 0 });
  await expect(title(page)).toHaveText('Set up DoD Studio');
  await expect(page.locator('#setup-step-title')).toHaveText('1. Set up Day of Defeat for movies');
  await expect(page.locator('.setup-page-mark').first()).toHaveText('1');
});

for (const size of [{ width: 800, height: 600 }, { width: 1200, height: 800 }]) {
  test(`Setup's buttons stay on screen, ${size.width}x${size.height}`, async ({ page }) => {
    await page.setViewportSize(size);
    await bootNewLook(page);
    await page.evaluate(() => document.querySelector('#setup-menu-btn').click());
    await page.locator('.setup-page-step').first().click();
    for (const id of ['#setup-skip-btn', '#setup-next-btn']) await expect(page.locator(id)).toBeInViewport({ ratio: 1 });
    expect(await page.locator('.setup-page').evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
  });
}

test('with the look off again every setting is back in its tab', async ({ page }) => {
  await bootNewLook(page, { settings: { ...NEW_LOOK_SETTINGS, new_ui: false } });
  await page.locator('[data-capture-subtab="configuration"]').click();
  const body = () => page.evaluate(() => document.body.innerHTML);
  const before = await body();
  const toggle = page.locator('#new-ui-row .setting-switch');
  await toggle.click();
  await expect(section(page, 'game')).toBeVisible();
  await toggle.click();
  await expect(page.locator('#tab-path-routing')).toBeVisible();
  expect(await body()).toBe(before);
});
