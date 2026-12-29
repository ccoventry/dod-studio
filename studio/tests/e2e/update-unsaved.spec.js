// Restart to Apply asks about an unsaved project from inside the update window
// (#2206), in the real app shell: the prompt must sit over that window and take
// the clicks, or the button reads as dead while the prompt waits underneath.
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
    };
  }, { project: PROJECT, demos: [demoOf('full', [1, 2])] });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.locator('#file-menu-btn').click();
  await page.locator('#recent-projects-menu').hover();
  await page.locator('.recent-project-item').click();
  await expect(page.locator('#session-file-indicator')).toHaveText('monday.dodstudio');
  // Ticking every highlight is saved in the project, so it is now unsaved.
  await page.evaluate(() => document.querySelector('#detail-select-all-cb').click());
  await expect(page.locator('#session-file-indicator')).toHaveText('monday.dodstudio • unsaved');
  await page.evaluate(() => window.__mockEmit('update_ready', null));
  await page.locator('#update-chip').click();
  await expect(page.locator('#update-modal')).toBeVisible();
});

const restarts = (page) => page.evaluate(() => window.__mockInvocations.filter((c) => c.cmd === 'restart_app').length);

test('Restart to Apply shows the unsaved prompt over the update window, and Cancel there restarts nothing', async ({ page }) => {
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
  await page.locator('#restart-to-apply-btn').click();
  await page.locator('#unsaved-changes-discard-btn').click({ timeout: 2000 });
  await expect.poll(() => restarts(page)).toBe(1);
});
