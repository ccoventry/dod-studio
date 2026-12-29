// The question before anything ends Studio while work runs (quit_question.js),
// in the real app shell: a Repair started through the real bridge is on the list
// by itself, closing and Restart to Apply ask the same thing about it, and it is
// only stopped on a yes.
import { test, expect, waitForBoot } from './fixtures.js';

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [], target_drives: [], render_export_dirs: [], recent_projects: [] }),
      get_render_jobs: () => [],
      // Runs until it is cancelled, as a long repair does.
      repair_demo_cmd: () => new Promise((resolve) => { window.__endRepair = resolve; }),
      cancel_demo_repair: () => window.__endRepair({ verdict: 'cancelled' }),
    };
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(async () => {
    const { repairDemo } = await import('/src/ipc_bridge.js');
    repairDemo('D:/demos/anzio.dem');
  });
});

const calls = (page, cmd) => page.evaluate((name) => window.__mockInvocations.filter((c) => c.cmd === name).length, cmd);
const closed = (page) => page.evaluate(() => window.__mockWindowDestroyed || 0);
const question = (page) => page.locator('#themed-confirm-modal');

test('Closing names the work running, and keeping Studio open stops none of it', async ({ page }) => {
  await page.evaluate(() => window.__mockCloseWindow());
  await expect(question(page)).toBeVisible();
  await expect(question(page).locator('.themed-confirm-detail')).toHaveCount(1);
  await expect(question(page).locator('.themed-confirm-detail')).toContainText('Repair: anzio.dem');
  await page.getByRole('button', { name: 'Keep Studio open' }).click();
  await expect(question(page)).toBeHidden();
  expect(await calls(page, 'cancel_demo_repair')).toBe(0);
  expect(await closed(page)).toBe(0);
});

test('Stop and close stops the work, then closes', async ({ page }) => {
  await page.evaluate(() => window.__mockCloseWindow());
  await page.getByRole('button', { name: 'Stop and close' }).click();
  await expect.poll(() => closed(page)).toBe(1);
  expect(await calls(page, 'cancel_demo_repair')).toBe(1);
  await expect(question(page)).toBeHidden();
});

test('Restart to Apply asks the same over the update window', async ({ page }) => {
  await page.evaluate(() => window.__mockEmit('update_ready', null));
  await page.locator('#update-chip').click();
  await page.locator('#restart-to-apply-btn').click();
  await expect(question(page).locator('.themed-confirm-detail')).toContainText('Repair: anzio.dem');
  await page.getByRole('button', { name: 'Restart later' }).click({ timeout: 2000 });
  expect(await calls(page, 'restart_app')).toBe(0);
  await page.locator('#restart-to-apply-btn').click();
  await page.getByRole('button', { name: 'Stop and restart' }).click({ timeout: 2000 });
  await expect.poll(() => calls(page, 'restart_app')).toBe(1);
  expect(await calls(page, 'cancel_demo_repair')).toBe(1);
});
