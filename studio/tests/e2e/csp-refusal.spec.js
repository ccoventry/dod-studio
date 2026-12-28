// fixtures.js's policy check sees a refusal (#2195's review). Green specs only
// prove that nothing was refused; this one makes the app shell try an inline
// script, which Studio's policy refuses, and expects the fixture to have
// caught the browser's refusal line. If Chromium's wording or its route to
// `page.on('console')` ever changes, this fails rather than every spec
// passing unguarded.
import { test, expect, waitForBoot } from './fixtures.js';

test('an inline script in the app shell is refused and the fixture catches it', async ({ page, cspRefusals }) => {
  await page.addInitScript(() => {
    window.__mockInvokeHandlers = {
      get_settings: () => ({ setup_dismissed: true, pinned_folders: [] }),
      scan_demo_folders: () => [],
    };
  });
  await page.goto('/index.html');
  await waitForBoot(page);
  await page.evaluate(() => {
    const script = document.createElement('script');
    script.textContent = 'window.__inlineScriptRan = true;';
    document.body.append(script);
  });
  await expect.poll(() => cspRefusals.length).toBeGreaterThan(0);
  expect(cspRefusals.every((line) => /inline script/.test(line))).toBe(true);
  expect(await page.evaluate(() => window.__inlineScriptRan)).toBeUndefined();
  // The refusal was this test's own doing; emptied so the fixture's check passes.
  cspRefusals.length = 0;
});
