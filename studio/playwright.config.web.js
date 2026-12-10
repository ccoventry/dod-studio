// Drives the built web analyzer (`npm run build:web`) in headless Chromium, at
// the address shape GitHub Pages serves it from. Run by ci.yml and by
// deploy_web.yml before it publishes. Set WEB_TEST_PORT to run it beside
// another checkout's.
import { defineConfig } from '@playwright/test';

const PORT = process.env.WEB_TEST_PORT || '5193';
const SITE = `http://localhost:${PORT}/dod-studio/`;

export default defineConfig({
  testDir: './tests/web',
  forbidOnly: !!process.env.CI,
  reporter: 'list',
  use: { baseURL: SITE, trace: 'retain-on-failure' },
  webServer: {
    command: `npm run preview:web -- --port ${PORT} --strictPort`,
    url: SITE,
    reuseExistingServer: false,
  },
});
