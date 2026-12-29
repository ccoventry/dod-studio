// TEMPORARY, dropped before the review ends: prints pictures of the project
// menus to the job log as SHOT lines.
import { test, waitForBoot } from './fixtures.js';

async function shot(page, name) {
  const jpeg = (await page.screenshot({ type: 'jpeg', quality: 80 })).toString('base64');
  const parts = jpeg.match(/.{1,3000}/g);
  parts.forEach((part, i) => console.log(`SHOT ${name} ${i + 1}/${parts.length} ${part}`));
}

test('pictures of the project menus', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, new_ui: true, recent_projects: ['D:/projects/wsod25.dodstudio', 'D:/projects/ktp_season8.dodstudio', 'D:/projects/fragmovie.dodstudio'] }),
      hook_dll_override_allowed: () => true,
      files_exist: ({ paths }) => paths.map(() => true),
      load_project_session: () => JSON.stringify({ version: '0.12.0', demos: [] }),
    };
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.locator('#file-menu-btn').click();
  await page.locator('#recent-projects-menu').hover();
  await page.locator('.recent-project-item').nth(1).click({ button: 'right' });
  await page.locator('.context-menu-item').last().hover();
  await shot(page, 'recent-menu');
});
