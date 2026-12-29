// commands_page.js — the Commands page (#1325), in the real app shell: the
// list and its search, a slider that redraws its diagram and changes the line,
// the off/on divider, and the Copy button.
import { test, expect, waitForBoot } from './fixtures.js';

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = { get_settings: () => ({ setup_dismissed: true }) };
    window.__copied = [];
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText: async (text) => { window.__copied.push(text); } },
    });
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.locator('.nav-tab-btn[data-nav="commands"]').click();
});

const page$ = (page) => page.locator('#commands-page');
const line = (page) => page$(page).locator('.cp-copy code').first();
const open = (page, title) => page.locator('#commands-list .cp-row').filter({ hasText: title }).first().click();

test('a slider redraws the diagram and changes the line that Copy takes', async ({ page }) => {
  await expect(page.locator('#pane-commands')).toBeVisible();
  await expect(page.locator('#pane-workspace')).toBeHidden();
  await expect(page$(page).locator('h2')).toHaveText('Crosshair size');
  await expect(line(page)).toHaveText('ds_hud_crosshair_scale 3');

  const svg = page$(page).locator('.cp-picture svg');
  const before = await svg.innerHTML();
  await page$(page).locator('.cp-slider').fill('8');
  await expect(line(page)).toHaveText('ds_hud_crosshair_scale 8');
  await expect(svg).toHaveAttribute('aria-label', 'Diagram: Crosshair size, Size 8x');
  expect(await svg.innerHTML()).not.toBe(before);

  await page$(page).getByRole('button', { name: 'Copy' }).first().click();
  await expect(page.locator('#toast-container')).toContainText('Copied: ds_hud_crosshair_scale 8');
  expect(await page.evaluate(() => window.__copied)).toEqual(['ds_hud_crosshair_scale 8']);
});

test('a command with several sliders keeps each value', async ({ page }) => {
  await open(page, 'Kill feed');
  await expect(line(page)).toHaveText('ds_hud_deathmsg max 8');
  await page$(page).locator('.cp-slider').fill('12');
  await page$(page).getByRole('button', { name: 'Icon size' }).click();
  await expect(line(page)).toHaveText('ds_hud_deathmsg scale 2');
  await expect(page$(page).locator('.cp-facts')).toContainText('1 to 8');
  await page$(page).getByRole('button', { name: 'Lines' }).click();
  await expect(line(page)).toHaveText('ds_hud_deathmsg max 12');
  await expect(page$(page).locator('.cp-facts')).toContainText('4 to 127');

  // Another command and back: still where it was left.
  await open(page, 'Weather');
  await open(page, 'Kill feed');
  await expect(line(page)).toHaveText('ds_hud_deathmsg max 12');
  await expect(page$(page).locator('.cp-value')).toHaveText('12 lines');
});

test('the spectator bars compare off and on, and Off changes the line', async ({ page }) => {
  await open(page, 'Hide the spectator bars');
  await expect(line(page)).toHaveText('ds_spec_hide_bars 1');
  const barWidth = () => page$(page).locator('svg .cp-bar').first().getAttribute('width');
  expect(Number(await barWidth())).toBe(1280);

  // Dragging only compares.
  await page$(page).locator('.cp-compare').fill('25');
  expect(Number(await barWidth())).toBe(640);
  await expect(line(page)).toHaveText('ds_spec_hide_bars 1');

  await page$(page).getByRole('button', { name: 'Off, 0' }).click();
  expect(Number(await barWidth())).toBe(2560);
  await expect(line(page)).toHaveText('ds_spec_hide_bars 0');
  await page$(page).getByRole('button', { name: 'On, 1' }).click();
  expect(Number(await barWidth())).toBe(0);
  await expect(line(page)).toHaveText('ds_spec_hide_bars 1');
});

test('the search narrows the list, and a refused command says where it goes', async ({ page }) => {
  const rows = page.locator('#commands-list .cp-row');
  await expect(rows).toHaveCount(78);
  await page.locator('#commands-search').fill('spray logos');
  await expect(rows).toHaveCount(1);
  await rows.first().click();
  await expect(rows.first()).toHaveAttribute('aria-current', 'true');
  await expect(page$(page)).toContainText('Studio refuses it in Initial and Scheduled Commands');
  await page.locator('#commands-search').fill('zzz');
  await expect(page.locator('#commands-list')).toHaveText('No command matches that.');
});

test('a failed copy says how to copy by hand', async ({ page }) => {
  await page.evaluate(() => { navigator.clipboard.writeText = async () => { throw new Error('denied'); }; });
  await page$(page).getByRole('button', { name: 'Copy' }).first().click();
  await expect(page.locator('#toast-container')).toContainText('Select the line and press Ctrl+C');
});

test('the slider stays put while its value gets longer', async ({ page }) => {
  await open(page, 'Kill feed');
  await page$(page).getByRole('button', { name: 'Height' }).click();
  const slider = page$(page).locator('.cp-slider');
  const at = async (value) => {
    await slider.fill(value);
    const { x, y, width } = await slider.boundingBox();
    return [x, y, width];
  };
  expect(await at('480')).toEqual(await at('90'));
});

test('the list is one Tab stop, and the arrow keys move in it', async ({ page }) => {
  await page.locator('#commands-search').focus();
  await page.keyboard.press('Tab');
  const row = (title) => page.locator('#commands-list .cp-row').filter({ hasText: title }).first();
  await expect(row('Crosshair size')).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(row('Pixel-perfect crosshair')).toBeFocused();
  await page.keyboard.press('ArrowUp');
  await expect(row('Crosshair size')).toBeFocused();
  await page.keyboard.press('End');
  await expect(row('Recording volume')).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(row('Recording volume')).toBeFocused();
  await page.keyboard.press('Home');
  await expect(row("Match the player's own view")).toBeFocused();
  await row('Pixel-perfect crosshair').focus();
  await page.keyboard.press('Enter');
  await expect(page$(page).locator('h2')).toHaveText('Pixel-perfect crosshair');
  await page.keyboard.press('Tab');
  expect(await page.evaluate(() => document.getElementById('commands-page').contains(document.activeElement))).toBe(true);

  // A search that leaves out the command on show makes its first row the stop.
  await page.locator('#commands-search').fill('weather');
  await expect(page.locator('#commands-list .cp-row[tabindex="0"]')).toHaveCount(1);
});

test('another tab hides the page, and the smallest window has no sideways scroll', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 600 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(800);
  await page.locator('.nav-tab-btn[data-nav="overviews"]').click();
  await expect(page.locator('#pane-commands')).toBeHidden();
});

test('every command draws', async ({ page }) => {
  // In one call: 78 rows at four round trips each take a slow machine past the
  // test's 30 seconds.
  const drawn = await page.evaluate(() => [...document.querySelectorAll('#commands-list .cp-row')].map((row) => {
    row.click();
    const shown = document.getElementById('commands-page');
    return {
      row: row.querySelector('span').textContent,
      title: shown.querySelector('h2').textContent,
      line: shown.querySelector('.cp-copy code').textContent,
    };
  }));
  expect(drawn).toHaveLength(78);
  drawn.forEach(({ row, title, line: text }) => {
    expect(title).toBe(row);
    expect(text, title).toMatch(/^(ds|mirv|hud|r)_/);
  });
});
