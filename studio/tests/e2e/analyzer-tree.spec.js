// The Demo Analyzer's Explorer tree (#572), driven against
// tests/e2e/analyzer-tree.html.
import { test, expect } from './fixtures.js';

// A Windows path inside a CSS attribute selector: each backslash doubled.
const css = (path) => path.replace(/\\/g, '\\\\');
const toggle = (page, path) => page.locator(`.tree-toggle[data-path="${css(path)}"]`);
const label = (page, path) => page.locator(`.tree-label[data-path="${css(path)}"]`);

async function gotoHarness(page) {
  await page.goto('/tests/e2e/analyzer-tree.html');
  await page.waitForFunction(() => window.__harnessReady === true);
}

test('an open folder still lists its subfolders after Refresh from elsewhere', async ({ page }) => {
  await gotoHarness(page);
  await toggle(page, 'D:\\').click();
  await toggle(page, 'D:\\Program Files (x86)').click();
  await expect(label(page, 'D:\\Program Files (x86)\\Steam')).toBeVisible();

  // Go somewhere else, then Refresh: Program Files (x86) stays open.
  await label(page, 'D:\\Users').click();
  await page.locator('#analyzer-tree-refresh-btn').click();

  await expect(label(page, 'D:\\Program Files (x86)\\Steam')).toBeVisible();
  await expect(page.locator('.tree-loading')).toHaveCount(0);
});

// A demo opened from Explorer deep in a cloud folder (#973): the list showed
// the folder and selected the demo only once every folder above it had been
// read, and every demo in all of them had been opened for its map.
const row = (page, path) => page.locator(`#analyzer-demo-tbody tr[data-path="${css(path)}"]`);

test('an opened demo is listed and selected while the folders above it are still read', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => { window.__held.add('D:\\Users'); window.__holdHeads = true; });
  // The analysis never finishes here, so its promise isn't handed back.
  await page.evaluate(() => { window.__openDemo('D:\\Users\\name\\x.dem'); });

  const x = row(page, 'D:\\Users\\name\\x.dem');
  await expect(x).toHaveClass(/selected/);
  await expect(row(page, 'D:\\Users\\name\\a.dem')).not.toHaveClass(/selected/);
  // The map waits for the start of the file, and says so.
  await expect(x.locator('td').nth(2)).toHaveText('…');

  await page.evaluate(() => window.__releaseHeads());
  await expect(x.locator('td').nth(2)).toHaveText('dod_anzio');

  // The tree reaches the folder once the folder above it is read.
  await expect(label(page, 'D:\\Users\\name')).toHaveCount(0);
  await page.evaluate(() => window.__release['D:\\Users']());
  await expect(label(page, 'D:\\Users\\name').locator('xpath=..')).toHaveClass(/selected/);
});

test("the Demos list says it is reading a folder whose names aren't in yet", async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => window.__held.add('D:\\Users\\name'));
  await page.evaluate(() => { window.__openDemo('D:\\Users\\name\\x.dem'); });
  await expect(page.locator('#analyzer-demo-tbody')).toHaveText('Reading this folder…');
  await page.evaluate(() => window.__release['D:\\Users\\name']());
  await expect(row(page, 'D:\\Users\\name\\x.dem')).toHaveClass(/selected/);
});

test('an open folder that cannot be read shows empty, not Loading… for good', async ({ page }) => {
  await gotoHarness(page);
  await toggle(page, 'D:\\').click();
  await toggle(page, 'D:\\Program Files (x86)').click();
  await expect(label(page, 'D:\\Program Files (x86)\\Steam')).toBeVisible();

  // It becomes unreadable, and everything is re-read from elsewhere.
  await page.evaluate(() => window.__unreadable.add('D:\\Program Files (x86)'));
  await label(page, 'D:\\Users').click();
  await page.locator('#analyzer-tree-refresh-btn').click();

  await expect(page.locator('.tree-loading')).toHaveCount(0);
  await expect(label(page, 'D:\\Program Files (x86)\\Steam')).toHaveCount(0);
});

// #992: a folder whose players are cached shows them from one lookup, and
// only the demos not read yet are read one by one; a cloud demo is not read.
test('a folder read before shows its players with no Reading players pass', async ({ page }) => {
  await gotoHarness(page);
  const reads = () => page.evaluate(() => window.__mockInvocations
    .filter((c) => c.cmd === 'index_demo_players' && c.args.paths.length > 0)
    .map((c) => c.args.paths));
  await page.evaluate((path) => {
    window.__cachedPlayers.add(path);
    // A read that is still going, so its counter stays up.
    window.__mockInvokeHandlers.index_demo_players = ({ paths }) => (paths.length ? new Promise(() => {}) : 0);
  }, 'D:\\Users\\name\\a.dem');
  await toggle(page, 'D:\\').click();
  await toggle(page, 'D:\\Users').click();
  await label(page, 'D:\\Users\\name').click();
  await expect.poll(reads).toEqual([['D:\\Users\\name\\x.dem']]);
  await expect(page.locator('#analyzer-player-status')).toHaveText('Reading players: 0 / 1 not read yet');

  // x.dem is read now (its players file written); open the folder again.
  await page.evaluate((path) => window.__cachedPlayers.add(path), 'D:\\Users\\name\\x.dem');
  await label(page, 'D:\\Users').click();
  await label(page, 'D:\\Users\\name').click();
  await expect(page.locator('#analyzer-demo-tbody tr')).toHaveCount(2);
  await expect(page.locator('#analyzer-player-status')).toHaveText('');
  expect(await reads()).toHaveLength(1);
});

test("a cloud folder's demos with no cache entry are not read", async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate((paths) => paths.forEach((p) => window.__cloud.add(p)),
    ['D:\\Users\\name\\a.dem', 'D:\\Users\\name\\x.dem']);
  await toggle(page, 'D:\\').click();
  await toggle(page, 'D:\\Users').click();
  await label(page, 'D:\\Users\\name').click();
  await expect(page.locator('#analyzer-player-status')).toContainText('2 demos on a cloud drive');
  const reads = await page.evaluate(() => window.__mockInvocations
    .filter((c) => c.cmd === 'index_demo_players' && c.args.paths.length > 0).length);
  expect(reads).toBe(0);
});

// Demos DoD Studio's own tests made (#2135): the backend leaves them out of
// the folder's list and says how many.
test('the Demos list says how many test demos it left out', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => {
    const browse = window.__mockInvokeHandlers.browse_directory;
    window.__mockInvokeHandlers.browse_directory = async (args) => {
      const listing = await browse(args);
      return { ...listing, test_demos: args.path === 'D:\\Users\\name' ? 2 : 0 };
    };
    window.__openDemo('D:\\Users\\name\\x.dem');
  });
  await expect(row(page, 'D:\\Users\\name\\a.dem')).toBeVisible();
  await expect(page.locator('#analyzer-demo-tbody tr').last())
    .toHaveText('2 test demos left out (Configuration → Pipeline → Show Test Demos).');

  // With a filter nothing matches, the line stays.
  await page.locator('#analyzer-filter-search').fill('dstest');
  await expect(page.locator('#analyzer-demo-tbody tr')).toHaveText([
    'No demos match the current filters.',
    '2 test demos left out (Configuration → Pipeline → Show Test Demos).',
  ]);
});

test('a right click on a demo in the list offers to add it, and opens nothing by itself (#1111)', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => { window.__openDemo('D:\\Users\\name\\x.dem'); });
  const other = row(page, 'D:\\Users\\name\\a.dem');
  await other.click({ button: 'right' });
  await expect(other).not.toHaveClass(/selected/);
  await expect(page.locator('.context-menu-item')).toHaveText(['Add to Queue', 'Open Folder in Explorer', 'Copy Demo Name', 'Copy Path']);
  await page.locator('.context-menu-item', { hasText: 'Add to Queue' }).click();
  expect(await page.evaluate(() => window.__added)).toEqual([['D:\\Users\\name\\a.dem']]);
});

test('the keys of a demo\'s menu leave the list behind it alone, and Shift+F10 opens it at the cursor (#1111)', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => { window.__openDemo('D:\\Users\\name\\x.dem'); });
  // The keys are the list's, as after a click in it.
  await page.locator('#analyzer-demo-table').dispatchEvent('click');
  const other = row(page, 'D:\\Users\\name\\a.dem');
  await other.click({ button: 'right' });
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await expect(page.locator('.context-menu')).toHaveCount(0);
  expect(await page.evaluate(() => window.__added)).toEqual([['D:\\Users\\name\\a.dem']]);
  await expect(page.locator('#analyzer-demo-tbody .keyboard-selected')).toHaveCount(0);
  await expect(other).not.toHaveClass(/selected/);
  await page.keyboard.press('ArrowDown');
  const cursor = page.locator('#analyzer-demo-tbody .keyboard-selected');
  await expect(cursor).toHaveCount(1);
  await page.keyboard.press('Shift+F10');
  await expect(page.locator('.context-menu-item.active')).toHaveText('Add to Queue');
  await page.keyboard.press('Escape');
  await expect(page.locator('.context-menu')).toHaveCount(0);
  await expect(cursor).toBeFocused();
});

test('the menu keys in an open menu leave it as it is, not the cursor\'s (#1111)', async ({ page }) => {
  await gotoHarness(page);
  await page.evaluate(() => { window.__openDemo('D:\\Users\\name\\x.dem'); });
  await page.locator('#analyzer-demo-table').dispatchEvent('click');
  await row(page, 'D:\\Users\\name\\a.dem').click({ button: 'right' });
  await page.keyboard.press('Shift+F10');
  await expect(page.locator('.context-menu')).toHaveAccessibleName('Actions for a.dem');
});
