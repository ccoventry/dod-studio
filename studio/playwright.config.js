// Frontend e2e config — drives tests/e2e/render-studio.html (a minimal
// harness, not the real app shell) in headless Chromium, with Tauri's IPC
// mocked out (vite.config.e2e.js). See tests/e2e/README.md for what this
// covers and, more importantly, what it doesn't.
import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './tests/e2e',
  forbidOnly: !!process.env.CI,
  testMatch: '**/*.spec.js',
  fullyParallel: true,
  // 4 workers on CI's 4-core runner (the default there is 2).
  workers: process.env.CI ? 4 : undefined,
  reporter: 'list',
  // Removes the temp folders a stopped run left behind (#1595).
  globalSetup: './tests/e2e/global-setup.js',
  use: {
    baseURL: 'http://localhost:5183',
    // A trace copies the whole page before and after every step, which makes the test with the most
    // steps take three times as long. So CI has none, only the picture taken when a test fails.
    trace: process.env.CI ? 'off' : 'retain-on-failure',
    // Goes in test-results/, which ci.yml keeps when a shard fails.
    screenshot: 'only-on-failure',
  },
  webServer: [
    {
      command: 'npm run dev:e2e',
      url: 'http://localhost:5183',
      reuseExistingServer: !process.env.CI,
    },
    // The built app shell under Studio's policy, for built-shell.spec.js
    // (#2195's review): the build takes about a second.
    {
      command: 'npm run preview:e2e',
      url: 'http://localhost:5184',
      reuseExistingServer: !process.env.CI,
    },
  ],
});
