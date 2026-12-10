// setting_values.js (#478): Capture > Commands' Show Setting Values, in the
// real app shell against the mocked IPC. Pins that the button is wired, that
// the window says where the values came from, and that the filter and search
// narrow the rows. What the backend lists is native's values_view.rs tests'.
import { test, expect, waitForBoot } from './fixtures.js';

const LIVE = {
  live: true,
  pid: 4242,
  notLive: null,
  error: null,
  gameDirFound: true,
  rows: [
    { name: 'fps_max', value: '250', protected: false, changedInGame: true,
      stated: [{ value: '100', kind: 'config', file: 'config.cfg', line: 2 }],
      applies: null, batchSets: null,
      startSets: { value: '100', kind: 'config', file: 'config.cfg', line: 2 } },
    { name: 'hud_deathnotice_time', value: '6', protected: false, changedInGame: false,
      stated: [
        { value: '6', kind: 'config', file: 'config.cfg', line: 3 },
        { value: '555', kind: 'initial' },
      ],
      applies: { value: '6', kind: 'config', file: 'config.cfg', line: 3 },
      batchSets: { value: '555', kind: 'initial' } },
    { name: 'volume', value: '0.8', protected: false, changedInGame: false, stated: [], applies: null, batchSets: null },
  ],
  notSettings: ['mirv_movie_fps'],
};

const FILES = {
  live: false,
  pid: null,
  notLive: null,
  error: null,
  gameDirFound: true,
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
async function setOnlyStated(page, on) {
  await page.evaluate((v) => {
    const box = document.querySelector('#setting-values-only-stated');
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

  // Every setting by default; then stated ones only.
  await expect(modal.locator('#setting-values-only-stated')).toBeVisible();
  await expect(modal.locator('#setting-values-only-stated')).not.toBeChecked();
  await expect(rows).toHaveCount(3);
  await setOnlyStated(page, true);
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0).locator('td').nth(2)).toContainText('Changed in the game');
  await expect(rows.nth(0)).toContainText('A newly started game sets 100 (config.cfg, line 2)');
  await expect(rows.nth(1)).toContainText('6 (config.cfg, line 3)');
  await expect(modal.locator('th')).toHaveText(['Setting', 'Value now', 'Set by', 'In a capture batch']);
  await expect(rows.nth(1).locator('td').nth(2)).toHaveText('6 (config.cfg, line 3)');
  await expect(rows.nth(1).locator('td').nth(3)).toHaveText('555 (Initial Commands)');
  await expect(modal.locator('.setting-values-count')).toHaveText('2 of 3 setting(s) shown.');
  await expect(modal.locator('.setting-values-not-settings')).toContainText('mirv_movie_fps');

  // Every setting, defaults included, then narrowed by name.
  await setOnlyStated(page, false);
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(2)).toContainText("The game's default, or changed in the game");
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

test('the window keeps its size and place while a name is typed', async ({ page }) => {
  const many = Array.from({ length: 60 }, (_, i) => ({ ...LIVE.rows[2], name: `cl_test${i}` }));
  await boot(page, { ...LIVE, rows: [...LIVE.rows, ...many] });
  await open(page);
  const content = page.locator('.setting-values-content');
  await expect(content.locator('.setting-values-body tr')).toHaveCount(63);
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
  await expect(modal.locator('th')).toHaveText(['Setting', 'Value', 'Set by', 'Also stated']);
  await expect(modal.locator('#setting-values-only-stated')).toBeHidden();
});

test('from the config files when the game is closed, labelled so', async ({ page }) => {
  await boot(page, FILES);
  await open(page);
  const modal = page.locator('#setting-values-modal');
  await expect(modal.locator('.setting-values-source')).toHaveText('From your config files (game not running)');
  await expect(modal.locator('.setting-values-notes')).toContainText('commands such as echo, say or connect are left out');
  await expect(modal.locator('.setting-values-body tr')).toHaveCount(1);
  await expect(modal.locator('.setting-values-not-settings')).toBeHidden();
  await expect(modal.locator('th')).toHaveText(['Setting', 'Value', 'Set by', 'Also stated']);
  // Every row here is stated, so the filter for them isn't offered.
  await expect(modal.locator('#setting-values-only-stated')).toBeHidden();
});

test("a running game that wasn't started by Studio says why the values are the files'", async ({ page }) => {
  await boot(page, { ...FILES, notLive: 'notListening' });
  await open(page);
  const modal = page.locator('#setting-values-modal');
  await expect(modal.locator('.setting-values-source')).toHaveText('From your config files');
  await expect(modal.locator('.setting-values-notes')).toContainText('was not started by DoD Studio');
});
