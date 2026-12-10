// setting_values.js (#478): Capture > Commands' Show Setting Values, in the
// real app shell against the mocked IPC. Pins that the button is wired, that
// the window says where the values came from, and that the filter and search
// narrow the rows, and that a value that isn't the default is blue (#1980). What the backend lists is native's values_view.rs tests'.
import { test, expect, waitForBoot } from './fixtures.js';

const LIVE = {
  live: true,
  pid: 4242,
  notLive: null,
  error: null,
  gameDirFound: true,
  defaultsOf: 'anniversary',
  rows: [
    { name: 'fps_max', value: '250', protected: false, changedInGame: true,
      default: { value: '100.0', otherBuild: null }, differsFromDefault: true,
      stated: [{ value: '100', kind: 'config', file: 'config.cfg', line: 2 }],
      applies: null, batchSets: null,
      startSets: { value: '100', kind: 'config', file: 'config.cfg', line: 2 } },
    { name: 'hud_deathnotice_time', value: '6', protected: false, changedInGame: false,
      default: { value: '6', otherBuild: null }, differsFromDefault: false,
      stated: [
        { value: '6', kind: 'config', file: 'config.cfg', line: 3 },
        { value: '555', kind: 'initial' },
      ],
      applies: { value: '6', kind: 'config', file: 'config.cfg', line: 3 },
      batchSets: { value: '555', kind: 'initial' } },
    { name: 'mirv_movie_fps', value: '30', protected: false, changedInGame: false, stated: [], applies: null, batchSets: null,
      default: null, differsFromDefault: false },
    { name: 'texgamma', value: '2.0', protected: false, changedInGame: false, stated: [], applies: null, batchSets: null,
      default: { value: '2.2', otherBuild: '2.5' }, differsFromDefault: true },
    { name: 'volume', value: '0.8', protected: false, changedInGame: false, stated: [], applies: null, batchSets: null,
      default: { value: '0.8', otherBuild: null }, differsFromDefault: false },
  ],
  notSettings: ['mirv_fov'],
};

const FILES = {
  live: false,
  pid: null,
  notLive: null,
  error: null,
  gameDirFound: true,
  defaultsOf: 'anniversary',
  rows: [LIVE.rows[1]],
  notSettings: [],
};

async function boot(page, answer) {
  await page.addInitScript((a) => {
    window.__mockInvokeHandlers = { setting_values: () => a };
  }, answer);
  await page.goto('/index.html');
  await waitForBoot(page);
}

// The first-run setup window sits over the app in a fresh test profile, so
// the controls are driven through the page rather than clicked.
async function setOnlyChanged(page, on) {
  await page.evaluate((v) => {
    const box = document.querySelector('#setting-values-only-changed');
    box.checked = v;
    box.dispatchEvent(new Event('change'));
  }, on);
}

async function search(page, text) {
  await page.evaluate((t) => {
    const box = document.querySelector('#setting-values-search');
    box.value = t;
    box.dispatchEvent(new Event('input'));
  }, text);
}

async function open(page) {
  await page.evaluate(() => document.querySelector('#setting-values-btn').click());
  await expect(page.locator('#setting-values-modal')).toBeVisible();
}

test('live from the game: every setting, with what the configs and lists say', async ({ page }) => {
  await boot(page, LIVE);
  await open(page);
  const modal = page.locator('#setting-values-modal');
  await expect(modal.locator('.setting-values-source')).toHaveText('Live from the game');
  const rows = modal.locator('.setting-values-body tr');

  // Every setting by default.
  await expect(modal.locator('#setting-values-only-changed')).toBeVisible();
  await expect(modal.locator('#setting-values-only-changed')).not.toBeChecked();
  await expect(rows).toHaveCount(5);
  await expect(modal.locator('th')).toHaveText(['Setting', 'Value now', 'Default', 'Set by', 'In a capture batch']);
  await expect(rows.nth(0).locator('td').nth(3)).toContainText('Changed in the game');
  await expect(rows.nth(0)).toContainText('A newly started game sets 100 (config.cfg, line 2)');
  await expect(rows.nth(1).locator('td').nth(3)).toHaveText('6 (config.cfg, line 3)');
  await expect(rows.nth(1).locator('td').nth(4)).toHaveText('555 (Initial Commands)');
  await expect(modal.locator('.setting-values-not-settings')).toContainText('mirv_fov');
  await expect(rows.nth(4).locator('td').nth(3)).toHaveText('The default');

  // Narrowed by name.
  await search(page, 'VOL');
  await expect(rows).toHaveCount(1);
  await expect(rows.nth(0)).toContainText('volume');

  // The request carries the command lists, and Close closes.
  const asked = await page.evaluate(() =>
    window.__mockInvocations.filter((c) => c.cmd === 'setting_values').map((c) => Object.keys(c.args ?? {}).sort())
  );
  expect(asked[0]).toEqual(['captureFps', 'customCommands', 'decalFlush', 'gamePath', 'hookRunsBatch', 'initCommands']);
  await page.evaluate(() => document.querySelector('#setting-values-close').click());
  await expect(modal).toBeHidden();
});

test('the settings changed from their default are blue, and can be listed alone', async ({ page }) => {
  await boot(page, LIVE);
  await open(page);
  const modal = page.locator('#setting-values-modal');
  const rows = modal.locator('.setting-values-body tr');
  await expect(modal.locator('.setting-values-notes')).toContainText('25th Anniversary');
  await expect(modal.locator('.setting-values-legend')).toContainText('Blue: changed from the default.');

  // The value's colour is the legend's blue only where it isn't the default.
  const colour = (locator) => locator.evaluate((el) => getComputedStyle(el).color);
  const blue = await colour(modal.locator('.setting-values-legend .setting-values-not-default'));
  const values = [];
  for (let i = 0; i < 5; i++) values.push((await colour(rows.nth(i).locator('td').nth(1).locator('code'))) === blue);
  expect(values).toEqual([true, false, false, true, false]);

  await expect(rows.nth(2).locator('td').nth(2)).toHaveText('Not known');
  await expect(rows.nth(3).locator('td').nth(2)).toHaveText('2.2 *');
  await expect(rows.nth(3).locator('td').nth(2).locator('[title]')).toHaveAttribute(
    'title', 'pre-Anniversary: 2.5\n25th Anniversary: 2.2');

  await setOnlyChanged(page, true);
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0)).toContainText('fps_max');
  await expect(rows.nth(1)).toContainText('texgamma');
  await expect(modal.locator('.setting-values-count')).toHaveText('2 of 5 setting(s) shown.');
});

test('the window keeps its size and place while a name is typed', async ({ page }) => {
  const many = Array.from({ length: 60 }, (_, i) => ({ ...LIVE.rows[4], name: `cl_test${i}` }));
  await boot(page, { ...LIVE, rows: [...LIVE.rows, ...many] });
  await open(page);
  const content = page.locator('.setting-values-content');
  await expect(content.locator('.setting-values-body tr')).toHaveCount(65);
  const before = await content.boundingBox();
  await search(page, 'volume');
  await expect(content.locator('.setting-values-body tr')).toHaveCount(1);
  expect(await content.boundingBox()).toEqual(before);
});

test('Refresh follows the game: live, then an error, then the files', async ({ page }) => {
  await page.addInitScript(([live, files]) => {
    const answers = [() => live, () => { throw new Error('no answer'); }, () => files];
    window.__mockInvokeHandlers = { setting_values: () => answers.shift()() };
  }, [LIVE, FILES]);
  await page.goto('/index.html');
  await waitForBoot(page);
  await open(page);
  const modal = page.locator('#setting-values-modal');
  const status = modal.locator('.setting-values-source');
  const refresh = () => page.evaluate(() => document.querySelector('#setting-values-refresh').click());
  await expect(status).toHaveClass(/setting-values-live/);

  // An error isn't drawn in the live view's green.
  await refresh();
  await expect(status).toContainText('no answer');
  await expect(status).not.toHaveClass(/setting-values-live/);
  await expect(modal.locator('.setting-values-body tr')).toHaveCount(0);

  await refresh();
  await expect(status).toHaveText('From your config files (game not running)');
  await expect(modal.locator('th')).toHaveText(['Setting', 'Value', 'Default', 'Set by', 'Also stated']);
});

test('from the config files when the game is closed, labelled so', async ({ page }) => {
  await boot(page, FILES);
  await open(page);
  const modal = page.locator('#setting-values-modal');
  await expect(modal.locator('.setting-values-source')).toHaveText('From your config files (game not running)');
  await expect(modal.locator('.setting-values-notes')).toContainText('commands such as echo, say or connect are left out');
  await expect(modal.locator('.setting-values-body tr')).toHaveCount(1);
  await expect(modal.locator('.setting-values-not-settings')).toBeHidden();
  await expect(modal.locator('th')).toHaveText(['Setting', 'Value', 'Default', 'Set by', 'Also stated']);
  await expect(modal.locator('.setting-values-legend')).not.toContainText('Orange');
  // Its one setting is stated, at its default.
  await setOnlyChanged(page, true);
  await expect(modal.locator('.setting-values-body tr')).toHaveCount(0);
});

test("a running game that wasn't started by Studio says why the values are the files'", async ({ page }) => {
  await boot(page, { ...FILES, notLive: 'notListening' });
  await open(page);
  const modal = page.locator('#setting-values-modal');
  await expect(modal.locator('.setting-values-source')).toHaveText('From your config files');
  await expect(modal.locator('.setting-values-notes')).toContainText('was not started by DoD Studio');
});
