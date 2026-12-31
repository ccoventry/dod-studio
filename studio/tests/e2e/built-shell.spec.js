// The built app shell under Studio's content security policy (#2157, #2195's
// review). The other specs boot index.html from the dev server's modules; this
// one boots the bundle `vite build` makes (`npm run preview:e2e`), with its
// inlined assets, module preload and hashed paths, and opens every main tab.
// fixtures.js fails it on any refusal the browser logs.
import { test, expect, waitForBoot } from './fixtures.js';

const TABS = ['workspace', 'demo-auditor', 'demo-analyzer', 'hd-textures', 'overviews', 'commands', 'blender'];

test('the built shell boots and opens every main tab with nothing refused', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [] }),
      scan_demo_folders: () => [],
    };
  });
  // The preview server playwright.config.js starts beside the dev server.
  const response = await page.goto('http://localhost:5184/index.html');
  expect(response.headers()['content-security-policy']).toContain("script-src 'self'");
  await waitForBoot(page);
  for (const tab of TABS) {
    await page.locator(`.nav-tab-btn[data-nav="${tab}"]`).click();
  }
});

test('the new look in the built shell shows its sidebar and loads its font from the bundle', async ({ page }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [], new_ui: true }),
      hook_dll_override_allowed: () => true,
      scan_demo_folders: () => [],
    };
  });
  await page.goto('http://localhost:5184/index.html');
  await waitForBoot(page);
  await expect(page.locator('.shell-sidebar')).toBeVisible();
  const loaded = await page.evaluate(async () => (await document.fonts.load('14px Outfit')).map((f) => f.status));
  expect(loaded).toEqual(['loaded']);
});
