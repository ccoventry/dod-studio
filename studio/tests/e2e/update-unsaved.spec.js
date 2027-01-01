// Restart to Apply and Download & Install ask about an unsaved project from
// inside the update window (#2206), in the real app shell: the prompt must sit
// over that window and take the clicks, or the button reads as dead while the
// prompt waits underneath.
import { test, expect, waitForBoot } from './fixtures.js';
import { demoOf } from '../../src/test_fixtures/recording_copies.js';

const PROJECT = 'D:/p/monday.dodstudio';

test.beforeEach(async ({ page }) => {
  await page.addInitScript((t) => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [], target_drives: [], render_export_dirs: [], recent_projects: [t.project] }),
      files_exist: ({ paths }) => paths.map(() => true),
      load_project_session: () => JSON.stringify({ version: '0.12.0', demos: t.demos }),
      locate_missing_demos: () => [],
      changed_demos: () => [],
      review_library_get: () => ({}),
      queue_match_groups: () => ({ demos: [], matches: [], split_halves: [] }),
      scan_demo_folders: () => [],
      check_for_update: () => ({ version: '9.9.9', current_version: '0.3.0', notes: null, pub_date: null }),
    };
  }, { project: PROJECT, demos: [demoOf('full', [1, 2])] });
});

/** Opens the recent project and leaves one change in it unsaved. */
async function openUnsavedProject(page) {
  await page.locator('#file-menu-btn').click();
  await page.locator('#recent-projects-menu').hover();
  await page.locator('.recent-project-item').click();
  await expect(page.locator('#session-file-indicator')).toHaveText('monday.dodstudio');
  // Ticking every highlight is saved in the project, so it is now unsaved.
  await page.evaluate(() => document.querySelector('#detail-select-all-cb').click());
  await expect(page.locator('#session-file-indicator')).toHaveText('monday.dodstudio • unsaved');
}

/** The update window with its update installed, over an unsaved project. */
async function openReadyToRestart(page) {
  await page.goto('/index.html');
  await waitForBoot(page);
  await openUnsavedProject(page);
  await page.evaluate(() => window.__mockEmit('update_ready', null));
  await page.locator('#update-chip').click();
  await expect(page.locator('#update-modal')).toBeVisible();
}

const calls = (page, cmd) => page.evaluate((name) => window.__mockInvocations.filter((c) => c.cmd === name).length, cmd);
const restarts = (page) => calls(page, 'restart_app');

test('Restart to Apply shows the unsaved prompt over the update window, and Cancel there restarts nothing', async ({ page }) => {
  await openReadyToRestart(page);
  await page.locator('#restart-to-apply-btn').click();
  await expect(page.locator('#unsaved-changes-modal')).toBeVisible();
  // The topmost element at Cancel's centre is Cancel, not the update window's scrim.
  const box = await page.locator('#unsaved-changes-cancel-btn').boundingBox();
  const topmost = await page.evaluate(([x, y]) => document.elementFromPoint(x, y)?.id, [box.x + box.width / 2, box.y + box.height / 2]);
  expect(topmost).toBe('unsaved-changes-cancel-btn');
  await page.locator('#unsaved-changes-cancel-btn').click({ timeout: 2000 });
  await expect(page.locator('#unsaved-changes-modal')).toBeHidden();
  expect(await restarts(page)).toBe(0);
});

test("Don't Save on the prompt over the update window restarts", async ({ page }) => {
  await openReadyToRestart(page);
  await page.locator('#restart-to-apply-btn').click();
  await page.locator('#unsaved-changes-discard-btn').click({ timeout: 2000 });
  await expect.poll(() => restarts(page)).toBe(1);
});

test("Download & Install downloads first, then asks over the update window: Cancel installs nothing, Don't Save installs once", async ({ page }) => {
  // The built shell (built-shell.spec.js): under the dev server Studio reads as
  // a local build, which never installs (updater_pane.js).
  await page.goto('http://localhost:5184/index.html');
  await waitForBoot(page);
  await openUnsavedProject(page);
  await page.locator('#update-chip').click();
  await expect(page.locator('#update-modal')).toBeVisible();
  await page.locator('#download-install-update-btn').click();
  await expect(page.locator('#unsaved-changes-modal')).toBeVisible();
  expect(await calls(page, 'download_update')).toBe(1);
  await page.locator('#unsaved-changes-cancel-btn').click({ timeout: 2000 });
  await expect(page.locator('#update-status-text')).toContainText('Downloaded, not installed');
  expect(await calls(page, 'install_update')).toBe(0);
  await expect(page.locator('#session-file-indicator')).toHaveText('monday.dodstudio • unsaved');
  await page.locator('#download-install-update-btn').click();
  await page.locator('#unsaved-changes-discard-btn').click({ timeout: 2000 });
  await expect.poll(() => calls(page, 'install_update')).toBe(1);
});

test('a download that ends after the update window was closed asks nothing and waits for a press', async ({ page }) => {
  await page.goto('http://localhost:5184/index.html');
  await waitForBoot(page);
  await openUnsavedProject(page);
  await page.evaluate(() => {
    window.__mockInvokeHandlers.download_update = () => new Promise((resolve) => { window.__endDownload = resolve; });
  });
  await page.locator('#update-chip').click();
  await page.locator('#download-install-update-btn').click();
  await expect.poll(() => calls(page, 'download_update')).toBe(1);
  await page.locator('#update-modal-close-btn').click();
  await expect(page.locator('#update-modal')).toBeHidden();
  await page.evaluate(() => window.__endDownload());
  await expect(page.locator('#update-chip')).toHaveText('Install the update');
  await expect(page.locator('#unsaved-changes-modal')).toBeHidden();
  expect(await calls(page, 'install_update')).toBe(0);
});
