// A queued demo's Split or Repair holds the project open (#2262): a job that
// ended in another project scanned its pieces or repaired copy into that one.
// The real app shell, with a job noted in the app's own registry by hand.
import { test, expect, waitForBoot } from './fixtures.js';

const GIB = 1024 ** 3;
const SPLIT_REFUSED = '"two_maps.dem" is being split or its maps are added: this project stays open until that ends.';
const REPAIR_REFUSED = '"damaged.dem" is being repaired or its repair is added: this project stays open until that ends.';

test.beforeEach(async ({ page }) => {
  await page.addInitScript((gib) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [], target_drives: [], render_export_dirs: [], recent_projects: ['D:/p/monday.dodstudio'] }),
      calculate_export_pool_space: () => 10 * gib,
      system_memory_bytes: () => 16 * gib,
      files_exist: ({ paths }) => paths.map(() => true),
      load_project_session: () => JSON.stringify({ version: '0.12.0', demos: [] }),
    };
  }, GIB);
  await page.goto('/index.html');
  await waitForBoot(page);
  await expect(page.locator('#load-project-btn')).toBeAttached();
});

/** Notes a `kind` job for `path` in the registry the app itself reads; its
 *  end is kept on `window.__endJob`. */
const beginJob = (page, path, kind) => page.evaluate(async ([p, k]) => {
  const { DEMO_JOB, beginDemoJob } = await import('/src/queue_demo_jobs.js');
  window.__endJob = beginDemoJob(p, DEMO_JOB[k]);
}, [path, kind]);
const endJob = (page) => page.evaluate(() => window.__endJob());
const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c), cmd);
const toasts = (page) => page.locator('#toast-container');

test('Ctrl+O while a demo is being split opens no dialog and says why', async ({ page }) => {
  await beginJob(page, 'C:/demos/two_maps.dem', 'SPLIT');
  await page.keyboard.press('Control+o');
  await expect(toasts(page)).toContainText(SPLIT_REFUSED);
  expect(await calls(page, 'plugin:dialog|open')).toEqual([]);
  await endJob(page);
});

test('Ctrl+N while a demo is being repaired starts no new session and says why', async ({ page }) => {
  await beginJob(page, 'C:/demos/damaged.dem', 'REPAIR');
  await page.keyboard.press('Control+n');
  await expect(toasts(page)).toContainText(REPAIR_REFUSED);
  await expect(toasts(page)).not.toContainText('Started a new session');
  await endJob(page);
});

test('Open Recent while a demo is being split opens nothing, and opens once the split ends', async ({ page }) => {
  await beginJob(page, 'C:/demos/two_maps.dem', 'SPLIT');
  await page.locator('#file-menu-btn').click();
  await page.locator('#recent-projects-menu').hover();
  await page.locator('.recent-project-item').click();
  await expect(toasts(page)).toContainText(SPLIT_REFUSED);
  expect(await calls(page, 'load_project_session')).toEqual([]);

  await endJob(page);
  await page.locator('#file-menu-btn').click();
  await page.locator('#recent-projects-menu').hover();
  await page.locator('.recent-project-item').click();
  await expect(page.locator('#session-file-indicator')).toHaveText('monday.dodstudio');
});
