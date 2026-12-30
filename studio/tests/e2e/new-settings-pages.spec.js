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

/** Ticks a highlight of the first demo for the next capture. */
async function tickForCapture(page) {
  await page.locator('#master-demo-table-body .demo-card-file').first().click();
  const item = page.locator('#detail-streaks-list .highlights-item').nth(1);
  await item.locator('.highlights-arrow').click();
  await item.getByRole('button', { name: 'Tick for capture' }).click();
}

/** The Half-Life list holds `names`; before the boot. */
const mockInstalls = (page, names) => page.addInitScript((all) => {
  document.addEventListener('DOMContentLoaded', () => {
    window.__mockInvokeHandlers.find_installs = () => all.map((name) => ({ name, path: `D:/Games/${name}`, hl_exe: `D:/Games/${name}/hl.exe`, build: 'anniversary' }));
  });
}, names);

test('Settings holds every control of today\'s Configuration but Players', async ({ page }) => {
  await openSettings(page);
  await expect(title(page)).toHaveText('Settings');
  await expect(page.locator('.config-tabs-nav')).toBeHidden();
  const lost = await page.evaluate(() => [...document.querySelectorAll('.config-tab-content:not(#tab-players) :is(input, select, button, textarea)')]
    .filter((control) => !control.closest('.settings-page'))
    .map((control) => control.id || control.outerHTML.slice(0, 120)));
  expect(lost).toEqual([]);
  // Nor anything else that could say something, a warning's line say: only the OBS group,
  // whose rows moved out of it.
  const left = await page.evaluate(() => [...document.querySelectorAll('.config-tab-content:not(#tab-players, #tab-custom-commands) [id]')]
    .filter((node) => !node.closest('.settings-page')).map((node) => node.id));
  expect(left).toEqual(['obs-settings-group']);
  expect(await page.locator('#update-modal :is(input, select)').count()).toBe(0);
  // The four update settings came from the update window, two items from the Help menu.
  for (const id of ['#config-update-channel', '#config-auto-check-updates', '#config-notify-updates', '#config-auto-check-hlae', '#update-check-btn', '#view-logs-btn']) {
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

test('a field has the row\'s name and no other, and its tooltip follows today\'s', async ({ page }) => {
  await openSettings(page);
  await expect(row(page, 'startLead').locator('input')).toHaveAccessibleName('Before the first kill');
  const others = await page.evaluate(() => [...document.querySelectorAll('.settings-page label.page-row-label')]
    // The label a slider is drawn in holds its box and says nothing.
    .filter(({ control }) => [...control.labels].filter((label) => !label.contains(control)).length !== 1).map((label) => label.textContent));
  expect(others).toEqual([]);
  await page.evaluate(() => { document.querySelector('#config-menu-scale-row label[data-left-off]').title = 'Changed since'; });
  await expect(page.locator('.page-row[data-row="menuSize"] .page-row-label')).toHaveAttribute('title', 'Changed since');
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

test('unticking a highlight tag in Settings takes it off the clips, with no dot left behind (#1132)', async ({ page }) => {
  await bootNewLook(page, { demos: 1 });
  await page.evaluate(() => {
    // A made-up row of two tags, drawn the way every page draws one.
    const row = document.createElement('div');
    row.id = 'detail-pane-tags';
    row.innerHTML = '<ul class="highlight-tags"><li class="highlight-tag" data-tag="melee">Melee</li><li class="highlight-tag" data-tag="pistol">Pistol</li></ul>';
    document.querySelector('#detail-pane').append(row);
  });
  await line(page, 'settings').click();
  await expect(row(page, 'highlightTags').getByRole('group')).toHaveCount(0);
  await expect(row(page, 'highlightTags').locator('.control-group').first()).toHaveCSS('flex-wrap', 'nowrap');
  for (const width of [1000, 1400]) {
    await page.setViewportSize({ width, height: 800 });
    // Each name is beside its switch, not under it.
    const under = await row(page, 'highlightTags').locator('.control-group').evaluateAll((lines) => lines
      .filter((node) => node.querySelector('label').getBoundingClientRect().left < node.querySelector('input').getBoundingClientRect().right)
      .map((node) => node.textContent));
    expect(under).toEqual([]);
  }
  await row(page, 'highlightTags').getByLabel('Pistol', { exact: true }).click();
  await expect.poll(() => page.evaluate(() => window.__saved.at(-1)?.hidden_highlight_tags)).toEqual(['pistol']);
  const chips = page.locator('#detail-pane-tags .highlight-tag');
  await expect(chips.nth(1)).toHaveAttribute('hidden', '');
  expect(await chips.first().evaluate((el) => getComputedStyle(el, '::after').content)).toBe('none');
  await row(page, 'highlightTags').getByLabel('Pistol', { exact: true }).click();
  expect(await chips.first().evaluate((el) => getComputedStyle(el, '::after').content)).toContain('·');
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
  await tickForCapture(page);
  await line(page, 'settings').click();
  const error = row(page, 'hlae').locator('.field-error-line');
  await expect(error).toBeVisible();
  const text = await error.textContent();
  expect(text.trim()).not.toBe('');
  await row(page, 'newLook').locator('.setting-switch').click();
  await expect(page.locator('.settings-page')).toHaveCount(0);
  await expect(page.locator('#tab-path-routing .input-row:has(#hlae-path-input) + .field-error-line')).toHaveText(text);
});

test('the line under what happens to a finished take names the Clips page, also once it was changed', async ({ page }) => {
  await openSettings(page);
  const takes = row(page, 'afterFinish');
  await expect(takes).toContainText('Delete them from the Clips page when you are done.');
  const choice = takes.locator('#config-take-after-finish');
  await choice.selectOption('recycle');
  await expect(takes).not.toContainText('from the Clips page');
  await choice.selectOption('keep');
  await expect(takes).toContainText('Delete them from the Clips page when you are done.');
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
  // A link presses the hidden tab whose place the section took, for what listens to it.
  await expect(page.locator('.config-tab-btn[data-tab="tab-drive-overrides"]')).toHaveClass(/active/);
  // The list stays beside whatever is being read.
  await expect(page.locator('.settings-nav')).toBeInViewport({ ratio: 1 });
});

test('Studio\'s own jumps to a setting land on it, from any page', async ({ page }) => {
  await openSettings(page, { demos: 1 });
  await line(page, 'clips').click();
  // The line over Start Capture Batch: each part opens its setting.
  await page.locator('#capture-summary-strip [data-part="mode"]').click();
  await expect(title(page)).toHaveText('Settings');
  await expect(page.locator('#config-capture-mode')).toBeFocused();
  await expect(page.locator('#config-capture-mode')).toBeInViewport();
  await expect(section(page, 'picture').locator('.page-card-head')).toBeInViewport({ ratio: 1 });
});

test('each page is where it was after another, though they share a scrolling pane', async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 600 });
  await openSettings(page, { demos: 1 });
  const pane = page.locator('#pane-details-config');
  const scrolled = () => pane.evaluate((el) => el.scrollTop);
  await line(page, 'demos').click();
  await expect(page.locator('#detail-streaks-list .highlights-item')).toHaveCount(6);
  expect(await scrolled()).toBe(0);
  await pane.evaluate((el) => { el.scrollTop = 40; });
  await line(page, 'settings').click();
  await expect(section(page, 'game').locator('.page-card-head')).toBeInViewport();
  await page.locator('.settings-nav-link[data-section="render"]').click();
  const top = () => section(page, 'render').evaluate((el) => Math.round(el.getBoundingClientRect().top));
  const before = await top();
  for (const other of ['players', 'analyzer', 'demos', 'clips', 'help']) {
    await line(page, other).click();
    await expect(section(page, 'render')).toBeHidden();
    await line(page, 'settings').click();
    await expect(section(page, 'render')).toBeVisible();
    expect(Math.abs(await top() - before)).toBeLessThanOrEqual(2);
  }
  await line(page, 'demos').click();
  expect(await scrolled()).toBe(40);
});

test('the Commands section checks the game\'s config files again when Settings opens', async ({ page }) => {
  await openSettings(page);
  const checks = () => page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'scan_game_configs').length);
  await line(page, 'demos').click();
  const before = await checks();
  await line(page, 'settings').click();
  await expect.poll(checks).toBeGreaterThan(before);
});

test('keys on Settings, Help and Setup stay off the page beneath', async ({ page }) => {
  await bootNewLook(page, { demos: 3 });
  const picked = () => page.evaluate(() => [...document.querySelectorAll('#master-demo-table-body tr')].findIndex((tr) => tr.classList.contains('table-row-selected')));
  await page.locator('#master-demo-table-body .demo-card-file').nth(1).click();
  const before = await picked();
  expect(before).toBe(1);
  await line(page, 'settings').click();
  await row(page, 'captureMode').locator('select').focus();
  await page.keyboard.press('ArrowDown');
  await expect(row(page, 'captureMode').locator('select')).not.toHaveValue('frame_sequence');
  expect(await picked()).toBe(before);
  await line(page, 'clips').click();
  await page.keyboard.press('ArrowDown');
  expect(await picked()).toBe(before);
  await line(page, 'demos').click();
  await line(page, 'help').click();
  await page.keyboard.press('ArrowDown');
  expect(await picked()).toBe(before);
  await page.evaluate(() => document.querySelector('#setup-menu-btn').click());
  await page.locator('#setup-game-folder').focus();
  await page.keyboard.press('ArrowUp');
  expect(await picked()).toBe(before);
  await line(page, 'demos').click();
  await page.keyboard.press('ArrowUp');
  expect(await picked()).not.toBe(before);
});

test('in today\'s look the arrows change a list of Configuration, not the demo picked', async ({ page }) => {
  await bootNewLook(page, { settings: { ...NEW_LOOK_SETTINGS, new_ui: false }, demos: 3 });
  const second = page.locator('#master-demo-table-body tr').nth(1);
  await second.click();
  await page.locator('[data-capture-subtab="configuration"]').click();
  await page.locator('.config-tab-btn[data-tab="tab-output-format"]').click();
  const mode = page.locator('#config-capture-mode');
  await mode.focus();
  await page.keyboard.press('ArrowDown');
  await expect(mode).not.toHaveValue('frame_sequence');
  await expect(second).toHaveClass(/table-row-selected/);
  // Off the field they are the queue's again.
  await mode.blur();
  await page.keyboard.press('ArrowDown');
  await expect(second).not.toHaveClass(/table-row-selected/);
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

for (const width of [800, 1000, 1200, 1310, 1440]) {
  test(`a long path and clip name show whole, ${width}px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const folder = 'D:/dodstudio-captures/season-14/playoffs/raw-takes-here';
    const install = 'Half-Life - PRE-Anniversary for Movies';
    const exe = 'D:/Programs/HLAE-2.194.0/HLAE.exe';
    await mockInstalls(page, [install]);
    await openSettings(page, { settings: { capture_mode: 'obs', hl_path: `D:/Games/${install}/hl.exe`, hlae_path: exe, ffmpeg_path: exe, obs_exe_path: exe, target_drives: [folder], render_export_dirs: [folder], clip_name_template: '{date}_{map}_{player}_{kills}k_{weapon}_{n}' } });
    // The folder's own check has answered, so its label stands beside it.
    await expect(page.locator('#target-drive-list .output-row-status')).toBeVisible();
    await expect(page.locator('#hl-install-choice')).toHaveValue(new RegExp(install));
    const cut = await page.locator(':is(#target-drive-list, #render-export-dir-list) input, :is(#config-clip-name-template, #hl-install-choice, #hlae-path-input, #ffmpeg-override-path-input, #config-obs-exe-path)')
      .evaluateAll((els) => els.filter((el) => el.scrollWidth > el.clientWidth).map((el) => `${el.id} ${el.scrollWidth} in ${el.clientWidth}`));
    expect(cut).toEqual([]);
    // The kill gaps' last word stays on the line of its number.
    const gaps = page.locator('.page-row[data-row="killGaps"]');
    const [number, unit] = [gaps.locator('#config-kill-gap-speed'), gaps.locator('[data-str="CAPTURE_CONFIG.KILL_GAPS_SPEED_UNIT"]')];
    await gaps.locator('#config-kill-gap-mode').selectOption('fast_forward');
    const [n, u] = [await number.boundingBox(), await unit.boundingBox()];
    expect(u.y).toBeLessThan(n.y + n.height);
  });
}

test('the Half-Life list opens over the rows under it, and Tab goes on to Browse', async ({ page }) => {
  // Enough of them to scroll, each with its Hide: neither may take the Tab.
  await mockInstalls(page, Array.from({ length: 14 }, (_, i) => `Half-Life ${i}`));
  await openSettings(page, { settings: { hl_path: 'D:/Games/Half-Life 3/hl.exe' } });
  await page.locator('#hl-install-choice').focus();
  const list = page.locator('.page-row[data-row="halfLife"] .search-select-panel');
  await expect(list).toBeVisible();
  const onTop = await list.evaluate((el) => {
    const { left, bottom } = el.getBoundingClientRect();
    return el.contains(document.elementFromPoint(left + 10, bottom - 4));
  });
  expect(onTop).toBe(true);
  await page.keyboard.press('Tab');
  await expect(page.locator('#hl-browse-btn')).toBeFocused();
});

test('a batch refused for a wrong HLAE path offers its setting', async ({ page }) => {
  await bootNewLook(page, { demos: 2 });
  await page.evaluate(() => {
    const h = window.__mockInvokeHandlers;
    h.locate_missing_demos = () => [];
    h.changed_demos = () => [];
    h.validate_paths = () => { throw new Error('HLAE executable not found at the specified path.'); };
    h.diagnose_executable_paths = ({ paths }) => paths.map((p) => (/hlae/i.test(p) ? 'not_found' : 'ok'));
  });
  await tickForCapture(page);
  await line(page, 'clips').click();
  await page.locator('.clips-run-btn').click();
  const toast = page.locator('#toast-container .toast', { hasText: 'HLAE executable not found' });
  await expect(toast).toHaveCount(1);
  await toast.getByRole('button', { name: 'Open the setting' }).click();
  await expect(title(page)).toHaveText('Settings');
  await expect(page.locator('#hlae-path-input')).toBeFocused();
  await expect(page.locator('.page-row[data-row="hlae"]')).toBeInViewport();
});

test('Help is a page: what the Help menu holds, by its line or Alt + H', async ({ page }) => {
  await bootNewLook(page);
  await page.keyboard.press('Alt+h');
  await expect(title(page)).toHaveText('Help');
  await expect(line(page, 'help')).toHaveAttribute('aria-current', 'page');
  // A menu item added later needs a row here, or a place on Settings.
  const items = await page.evaluate(() => [...document.querySelectorAll('.menu-dropdown[data-menu="help"] .menu-dropdown-item')].map((item) => item.id));
  expect(items.sort()).toEqual(['about-menu-btn', 'commands-menu-btn', 'guide-menu-btn', 'report-menu-btn', 'setup-menu-btn', 'whats-new-menu-btn']);
  await expect(page.locator('.help-page .page-row-label')).toHaveText([
    'Set up DoD Studio', 'Guide', 'Console commands', "What's new", 'Report a problem or suggest something', 'About DoD Studio',
  ]);
  for (const [id, modal] of [['whats-new', '#whats-new-modal'], ['report', '#report-modal'], ['about', '#about-modal']]) {
    await page.locator(`.help-page .page-row[data-row="${id}"] button`).click();
    await expect(page.locator(modal)).toBeVisible();
    await page.locator(`${modal} button:text-is("Close")`).click();
    await expect(page.locator(modal)).toBeHidden();
  }
  // The online pages open in the browser (help-links.spec.js has the rest).
  await page.locator('.help-page .page-row[data-row="guide"] button').click();
  await page.locator('.help-page .page-row[data-row="commands"] button').click();
  await expect.poll(() => page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'plugin:opener|open_url').map((c) => c.args.url)))
    .toEqual(['https://github.com/ccoventry/dod-studio/wiki/Guide', 'https://github.com/ccoventry/dod-studio/wiki/Commands']);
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
  // Alt + H from there leaves nothing of the closed menu under the keyboard.
  await page.keyboard.press('Alt+h');
  await expect(title(page)).toHaveText('Help');
  await expect(title(page)).toBeFocused();
});

test('the keyboard goes along to a page that opens, and with the switch', async ({ page }) => {
  await bootNewLook(page);
  await line(page, 'help').click();
  await page.locator('.help-page .page-row[data-row="setup"] button').press('Enter');
  await expect(title(page)).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.locator('.setup-page :focus')).toHaveCount(1);
  await line(page, 'settings').click();
  await page.locator('#config-new-ui').press('Space');
  await expect(page.locator('.settings-page')).toHaveCount(0);
  await expect(page.locator('#config-new-ui')).toBeFocused();
  await page.locator('#config-new-ui').press('Space');
  await expect(page.locator('.settings-page #config-new-ui')).toBeFocused();
});

test('Setup is a page, its steps listed with what each one found', async ({ page }) => {
  await bootNewLook(page);
  await line(page, 'help').click();
  await page.locator('.help-page .page-row[data-row="setup"] button').click();
  await expect(title(page)).toHaveText('Set up DoD Studio');
  await expect(page.locator('#setup-modal')).toBeHidden();
  const steps = page.locator('.setup-page-step');
  await expect(steps).toHaveCount(6);
  await expect(steps.nth(1).locator('.setup-page-step-name')).toHaveText('HLAE');
  await expect(steps.nth(1)).toContainText('D:/HLAE/HLAE.exe');
  await expect(page.getByRole('region', { name: /^\d\. / })).toBeVisible();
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
  // From Help it goes back to Help, and from there a line of the sidebar still leaves.
  await line(page, 'help').click();
  await page.locator('.help-page .page-row[data-row="setup"] button').click();
  await page.locator('#setup-skip-btn').click();
  await expect(title(page)).toHaveText('Help');
  await expect(page.locator('.help-page')).toBeVisible();
  await line(page, 'demos').click();
  await expect(title(page)).toHaveText('Demos');
  await expect(page.locator('.help-page')).toBeHidden();
});

test('a page that changes behind an open window leaves the keyboard in it', async ({ page }) => {
  await bootNewLook(page);
  await line(page, 'help').click();
  await page.locator('.help-page .page-row[data-row="report"] button').click();
  await page.locator('#report-description').focus();
  await page.evaluate(() => document.querySelector('.nav-tab-btn[data-nav="demo-analyzer"]').click());
  await expect(title(page)).toHaveText('Analyzer');
  await expect(page.locator('#report-description')).toBeFocused();
});

test('leaving Setup keeps the folder picked for Finish', async ({ page }) => {
  await bootNewLook(page, { settings: { setup_dismissed: false, hl_path: '', hlae_path: '', target_drives: [] }, demos: 0 });
  const saved = () => page.evaluate(() => window.__saved.map((s) => s.setup_dismissed).filter((d) => d !== undefined));
  const openSetup = () => page.evaluate(() => document.querySelector('#setup-menu-btn').click());
  const last = page.locator('.setup-page-step').last();
  await openSetup();
  await last.click();
  await page.locator('#setup-demos-browse').click();
  await expect(page.locator('#setup-step-content')).toContainText('D:/demos');
  await line(page, 'demos').click();
  await expect(title(page)).toHaveText('Demos');
  expect(await saved()).not.toContain(true);
  await openSetup();
  await last.click();
  await expect(page.locator('#setup-step-content')).toContainText('D:/demos');
  await page.locator('#setup-next-btn').click();
  await expect(title(page)).toHaveText('Demos');
  await expect.poll(() => page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'scan_directory').length)).toBe(1);
  await openSetup();
  await page.locator('#setup-skip-btn').click();
  // The keyboard goes on from the title that Demos shows, its own.
  await expect(page.locator('.demos-title')).toBeFocused();
  await expect.poll(saved).toContain(true);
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

test('a line already on the page names the place that the look now on has', async ({ page }) => {
  await bootNewLook(page, { settings: { ...NEW_LOOK_SETTINGS, new_ui: false, hlae_path: '' }, demos: 2 });
  await page.locator('[data-capture-subtab="configuration"]').click();
  const line = page.locator('#disk-space-warning-banner');
  const summary = page.locator('.capture-summary-part').first();
  const toggle = page.locator('#new-ui-row .setting-switch');
  const today = async () => {
    await expect(line).toContainText('on Configuration → Paths');
    await expect(summary).toHaveAttribute('title', 'Open this setting in Configuration');
  };
  await today();
  await toggle.click();
  await expect(line).toContainText('in Settings, under Game');
  await expect(summary).toHaveAttribute('title', 'Open this setting in Settings');
  await toggle.click();
  await today();
});

test('with the look off again every setting is back in its tab', async ({ page }) => {
  await bootNewLook(page, { settings: { ...NEW_LOOK_SETTINGS, new_ui: false }, demos: 2 });
  await page.locator('[data-capture-subtab="configuration"]').click();
  // The scan's message is part of the page while it shows.
  await expect(page.locator('#toast-container .toast')).toHaveCount(0, { timeout: 15000 });
  // Today's review list lists its players once it is reached, and the Demos page at once.
  await page.evaluate(() => document.querySelector('#review-hltv-select').dispatchEvent(new Event('focus')));
  const body = () => page.evaluate(() => document.body.innerHTML);
  const before = await body();
  const toggle = page.locator('#new-ui-row .setting-switch');
  await toggle.click();
  await expect(section(page, 'game')).toBeVisible();
  await toggle.click();
  await expect(page.locator('#tab-path-routing')).toBeVisible();
  expect(await body()).toBe(before);
  // Nothing of it listens on: the tabs and the queue's arrows are today's again.
  await page.locator('.config-tab-btn[data-tab="tab-pipeline"]').click();
  expect(await page.evaluate(() => 'page' in document.documentElement.dataset)).toBe(false);
  await page.locator('[data-capture-subtab="highlights"]').click();
  await page.locator('#master-demo-table-body tr').first().click();
  await page.keyboard.press('ArrowDown');
  await expect(page.locator('#master-demo-table-body tr').nth(1)).toHaveClass(/table-row-selected/);
});
