// The right-click menu of a file or folder a page names (file_menu.js, #1111),
// each on the page's own harness, or in the real shell for Configuration.
// Blender's results are in blender.spec.js.
import { test, expect, waitForBoot } from './fixtures.js';

test.use({ permissions: ['clipboard-read', 'clipboard-write'] });

const menu = (page) => page.locator('.context-menu');
const item = (page, label) => menu(page).getByRole('menuitem', { name: label, exact: true });
const labels = (page) => menu(page).getByRole('menuitem').allTextContents();
const calls = (page, cmd) => page.evaluate((c) => window.__mockInvocations.filter((i) => i.cmd === c).map((i) => i.args), cmd);

async function goto(page, path) {
  await page.goto(path);
  await page.waitForFunction(() => window.__harnessReady === true);
}

test("in a capture history, a video plays, a take's folder is shown, and what is gone has no menu", async ({ page }) => {
  await goto(page, '/tests/e2e/capture-history.html');
  await page.locator('.capture-history-toggle').first().click();
  const take = page.locator('.capture-history-line[data-take-status="exists"]');
  const render = (text) => take.locator('.capture-history-render', { hasText: text });
  // One that failed made no video, and doesn't show its take's menu instead.
  await render('codec not found').click({ button: 'right', position: { x: 5, y: 5 } });
  await expect(menu(page)).toHaveCount(0);
  await render('live.mov').click({ button: 'right', position: { x: 5, y: 5 } });
  expect(await labels(page)).toEqual(['Play', 'Show in folder', 'Copy Path']);
  await page.evaluate(() => { window.__mockInvokeHandlers.play_video = () => null; });
  await item(page, 'Play').click();
  await expect.poll(() => calls(page, 'play_video')).toEqual([{ path: 'D:/out/live.mov' }]);

  await take.click({ button: 'right', position: { x: 5, y: 5 } });
  expect(await labels(page)).toEqual(['Show in folder', 'Copy Path']);
  await item(page, 'Show in folder').click();
  await expect.poll(() => page.evaluate(() => window.__revealed)).toEqual(['D:/caps/live_session/chain_01_b1']);

  const gone = page.locator('.capture-history-line[data-take-status="gone"]');
  await gone.click({ button: 'right', position: { x: 5, y: 5 } });
  await expect(menu(page)).toHaveCount(0);
});

test("Last Batch's takes have it, but not one that has no take", async ({ page }) => {
  await goto(page, '/tests/e2e/batch-results.html');
  const block = (key, captured) => ({ take_key: key, demo_name: 'anzio.dem', source_streak_indices: [], captured, renderable: captured, bytes: captured ? 5e8 : 0, take_folder: `C:/caps/${key}` });
  await page.evaluate((blocks) => {
    window.__ended('completed', '');
    window.__verified({ total_count: 2, captured_count: 1, renderable_count: 1, blocks }, { streaks: [] });
  }, [block('a', true), block('c', false)]);
  const rows = page.locator('#batch-results tbody tr');
  await rows.nth(0).click({ button: 'right' });
  await item(page, 'Copy Path').click();
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe('C:/caps/a');
  await rows.nth(1).click({ button: 'right' });
  await expect(menu(page)).toHaveCount(0);
});

test("a folder's row in Configuration has it beside its box, for what the box says now", async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, target_drives: ['E:/caps'], render_export_dirs: ['F:/clips'] }),
    };
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  const openTab = (tab) => page.evaluate((t) => {
    document.querySelector('[data-capture-subtab="configuration"]').click();
    document.querySelector(`[data-tab="${t}"]`).click();
  }, tab);
  await openTab('tab-render-output');
  await page.locator('#render-export-dir-list .list-editor-browse-btn').click({ button: 'right' });
  await expect(menu(page)).toHaveAccessibleName('Actions for clips');
  await page.keyboard.press('Escape');
  await openTab('tab-drive-overrides');
  const row = page.locator('#target-drive-list .list-editor-row');
  await row.locator('.list-editor-field').fill('E:/other');
  await row.locator('.list-editor-browse-btn').click({ button: 'right' });
  await expect(menu(page)).toHaveAccessibleName('Actions for other');
  await item(page, 'Show in folder').click();
  await expect.poll(() => calls(page, 'reveal_in_explorer')).toEqual([{ path: 'E:/other' }]);
  // The box's own right click is about its text.
  await row.locator('.list-editor-field').click({ button: 'right' });
  await expect(item(page, 'Show in folder')).toHaveCount(0);
});
