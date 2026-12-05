// File → Open Recent (#935), driven against tests/e2e/recent-projects.html.
import { test, expect } from './fixtures.js';

async function gotoHarness(page, list) {
  await page.goto('/tests/e2e/recent-projects.html');
  await page.waitForFunction(() => window.__harnessReady === true);
  await page.evaluate((l) => window.__recent.load(l), list);
}

async function openRecentMenu(page) {
  await page.locator('#file-menu-btn').click();
  await page.locator('#recent-projects-menu').hover();
  await expect(page.locator('#recent-projects-panel')).toBeVisible();
}

const loads = (page) => page.evaluate(() =>
  window.__mockInvocations.filter((c) => c.cmd === 'load_project_session').map((c) => c.args.path));

test('the list shows each file name with its folder, and opens one like Load Session', async ({ page }) => {
  await gotoHarness(page, ['D:/projects/monday.json', 'D:/projects/old/wsod25.json']);
  await openRecentMenu(page);
  const items = page.locator('.recent-project-item');
  await expect(items).toHaveCount(2);
  await expect(items.nth(0).locator('.recent-project-name')).toHaveText('monday.json');
  await expect(items.nth(1).locator('.recent-project-folder')).toHaveText('D:/projects/old');
  await expect(items.nth(1)).toHaveAttribute('title', 'D:/projects/old/wsod25.json');

  await items.nth(1).click();
  await expect(page.locator('#session-file-indicator')).toHaveText('wsod25.json');
  expect(await loads(page)).toEqual(['D:/projects/old/wsod25.json']);
  // The menu closed, and the opened project went to the top and was saved.
  await expect(page.locator('#file-menu-panel')).toBeHidden();
  expect(await page.evaluate(() => window.__recent.list()))
    .toEqual(['D:/projects/old/wsod25.json', 'D:/projects/monday.json']);
  expect(await page.evaluate(() => window.__saved.at(-1)))
    .toEqual(['D:/projects/old/wsod25.json', 'D:/projects/monday.json']);
});

test('unsaved changes are asked about first, and Cancel opens nothing', async ({ page }) => {
  await gotoHarness(page, ['D:/projects/monday.json']);
  await page.evaluate(() => window.__markDirty());
  await openRecentMenu(page);
  await page.locator('.recent-project-item').click();
  await expect(page.locator('#unsaved-changes-modal')).toBeVisible();
  await page.locator('#unsaved-changes-cancel-btn').click();
  expect(await loads(page)).toEqual([]);

  await openRecentMenu(page);
  await page.locator('.recent-project-item').click();
  await page.locator('#unsaved-changes-discard-btn').click();
  await expect(page.locator('#session-file-indicator')).toHaveText('monday.json');
  expect(await loads(page)).toEqual(['D:/projects/monday.json']);
});

test('the unsaved-changes prompt names the loaded project, or says there is none (#1747)', async ({ page }) => {
  await gotoHarness(page, ['D:/projects/monday.json', 'D:/projects/old/wsod25.json']);
  await page.evaluate(() => window.__markDirty());
  await openRecentMenu(page);
  await page.locator('.recent-project-item').first().click();
  await expect(page.locator('#unsaved-changes-target')).toContainText("isn't saved to a project yet");
  await page.locator('#unsaved-changes-discard-btn').click();
  await expect(page.locator('#session-file-indicator')).toHaveText('monday.json');

  await page.evaluate(() => window.__markDirty());
  await openRecentMenu(page);
  await page.locator('.recent-project-item').nth(1).click();
  await expect(page.locator('#unsaved-changes-target')).toContainText('monday.json');
  await expect(page.locator('#unsaved-changes-target')).not.toContainText('projects');
  await page.locator('#unsaved-changes-cancel-btn').click();
});

test("the prompt says Save and Dont Save when nothing closes, and the close wording only when closing (#1747)", async ({ page }) => {
  await gotoHarness(page, ['D:/projects/monday.json']);
  await page.evaluate(() => window.__markDirty());
  await openRecentMenu(page);
  await page.locator('.recent-project-item').click();
  await expect(page.locator('#unsaved-changes-summary')).toHaveText('DoD Studio has unsaved changes. Save your session first?');
  await expect(page.locator('#unsaved-changes-save-btn')).toHaveText('Save');
  await expect(page.locator('#unsaved-changes-discard-btn')).toHaveText("Don't Save");
  await page.locator('#unsaved-changes-cancel-btn').click();

  await page.evaluate(() => { window.__closing = window.__request({ closing: true }); });
  await expect(page.locator('#unsaved-changes-summary')).toHaveText('DoD Studio has unsaved changes. Save your session before closing?');
  await expect(page.locator('#unsaved-changes-save-btn')).toHaveText('Save & Close');
  await expect(page.locator('#unsaved-changes-discard-btn')).toHaveText('Close Without Saving');
  await page.locator('#unsaved-changes-cancel-btn').click();
  expect(await page.evaluate(() => window.__closing)).toBe(false);
});

test('a project this build may not save over says Save will make a copy (#1747)', async ({ page }) => {
  await gotoHarness(page, ['D:/projects/monday.json', 'D:/projects/old/wsod25.json']);
  await page.evaluate(() => { window.__project = { version: '0.12.0', schema: 2, saveNeeds: 2, demos: [] }; });
  await openRecentMenu(page);
  await page.locator('.recent-project-item').first().click();
  await expect(page.locator('#session-file-indicator')).toHaveText('monday.json');
  await page.evaluate(() => window.__markDirty());
  await expect(page.locator('#unsaved-changes-modal')).toBeHidden();
  await openRecentMenu(page);
  await page.locator('.recent-project-item').nth(1).click();
  await expect(page.locator('#unsaved-changes-target')).toHaveText('monday.json was saved by a newer DoD Studio, so Save will ask where to put a copy.');
  await expect(page.locator('#unsaved-changes-target')).not.toContainText('Save writes to');
  await page.locator('#unsaved-changes-cancel-btn').click();
});

test('a very long project name wraps inside the prompt (#1747)', async ({ page }) => {
  await gotoHarness(page, ['D:/projects/monday.json']);
  const long = `${'x'.repeat(120)}.dodstudio`;
  await page.evaluate((name) => {
    window.__project = { version: '0.12.0', demos: [] };
    return window.__recent.load([`D:/projects/${name}`, 'D:/projects/monday.json']);
  }, long);
  await openRecentMenu(page);
  await page.locator('.recent-project-item').first().click();
  await expect(page.locator('#session-file-indicator')).toBeVisible();
  await page.evaluate(() => {
    window.__markDirty();
    document.querySelector('#unsaved-changes-modal').style.cssText = 'display:block;width:480px';
    window.__request();
  });
  const fits = await page.evaluate(() => {
    const el = document.querySelector('#unsaved-changes-target');
    return { wraps: el.scrollWidth <= el.clientWidth, text: el.textContent.includes('xxxx') };
  });
  expect(fits).toEqual({ wraps: true, text: true });
});

test('a second request while the prompt is open answers the first as Cancel, so nobody waits for ever (#1747)', async ({ page }) => {
  await gotoHarness(page, ['D:/projects/monday.json']);
  const outcomes = await page.evaluate(async () => {
    const seen = [];
    const first = window.__request().then((o) => seen.push(['first', o]));
    const second = window.__request({ closing: true }).then((o) => seen.push(['second', o]));
    await first;
    document.querySelector('#unsaved-changes-discard-btn').click();
    await second;
    return seen;
  });
  expect(outcomes).toEqual([['first', false], ['second', 'discard']]);
  const logged = await page.evaluate(() => window.__mockInvocations
    .filter((c) => c.cmd === 'log_frontend_event').map((c) => c.args.message));
  expect(logged.filter((l) => l.includes('earlier save prompt was answered as Cancel'))).toHaveLength(1);
});

test('a file that is gone is dimmed, and choosing it offers to remove it', async ({ page }) => {
  await gotoHarness(page, ['D:/projects/monday.json', 'D:/projects/gone.json']);
  await page.evaluate(() => { window.__missing = ['D:/projects/gone.json']; });
  await openRecentMenu(page);
  const gone = page.locator('.recent-project-item', { hasText: 'gone.json' });
  await expect(gone).toHaveClass(/missing/);
  await expect(gone.locator('.recent-project-name')).toHaveText('gone.json (missing)');
  await expect(page.locator('.recent-project-item', { hasText: 'monday.json' })).not.toHaveClass(/missing/);

  await gone.click();
  await expect(page.locator('#themed-confirm-modal')).toBeVisible();
  await expect(page.locator('#themed-confirm-ok-btn')).toHaveText('Remove from list');
  await page.locator('#themed-confirm-ok-btn').click();
  expect(await loads(page)).toEqual([]);
  expect(await page.evaluate(() => window.__recent.list())).toEqual(['D:/projects/monday.json']);
  expect(await page.evaluate(() => window.__saved.at(-1))).toEqual(['D:/projects/monday.json']);
});

test('Clear Recent empties the list, and an empty list says so with Clear Recent greyed out', async ({ page }) => {
  await gotoHarness(page, ['D:/projects/monday.json']);
  await openRecentMenu(page);
  await page.locator('#clear-recent-projects-btn').click();
  expect(await page.evaluate(() => window.__recent.list())).toEqual([]);

  await openRecentMenu(page);
  await expect(page.locator('.recent-project-item')).toHaveCount(0);
  await expect(page.locator('#recent-projects-panel')).toContainText('No recent sessions');
  await expect(page.locator('#clear-recent-projects-btn')).toBeDisabled();
});

test('clicking the Open Recent row itself keeps the File menu open', async ({ page }) => {
  await gotoHarness(page, ['D:/projects/monday.json']);
  await page.locator('#file-menu-btn').click();
  await page.locator('#recent-projects-menu > span').first().click();
  await expect(page.locator('#file-menu-panel')).toBeVisible();
});

test('opening a project says so on the queue\'s line, then while it looks for missing demos (#958)', async ({ page }) => {
  await gotoHarness(page, ['D:/projects/monday.json']);
  await page.evaluate(() => { window.__hold = true; });
  await openRecentMenu(page);
  await page.locator('.recent-project-item').click();

  const line = page.locator('#scan-status');
  const bar = page.locator('#scan-progress');
  await expect(line).toHaveText(/^Opening the project… · 0:0\d$/);
  await expect(bar).toHaveJSProperty('hidden', false);
  await expect(bar).toHaveClass(/indeterminate/);

  await expect.poll(() => page.evaluate(() => typeof window.__release.load)).toBe('function');
  await page.evaluate(() => window.__release.load());
  await expect(line).toHaveText(/^Checking the project's demos are where they were… · 0:0\d$/);
  // The backend says how many it looks for once the search starts.
  await page.evaluate(() => window.__mockEmit('missing_demos_search', { missing: 3 }));
  await expect(line).toHaveText(/^Looking for 3 missing demos… · 0:0\d$/);
  await expect(bar).toHaveClass(/indeterminate/);

  await expect.poll(() => page.evaluate(() => typeof window.__release.search)).toBe('function');
  await page.evaluate(() => window.__release.search());
  // Not the line from before the open (a last scan's "Done in…").
  await expect(line).toHaveText('Opened the project: 0 demos');
  await expect(bar).toHaveJSProperty('hidden', true);
  await expect(page.locator('#session-file-indicator')).toHaveText('monday.json');
});
