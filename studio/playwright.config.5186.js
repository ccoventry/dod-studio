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
    baseURL: 'http://localhost:5186',
    trace: 'retain-on-failure',
  },
  webServer: {
    command: 'npx vite --config vite.config.e2e.js --port 5186 --strictPort',
    url: 'http://localhost:5186',
    reuseExistingServer: !process.env.CI,
  },
});
