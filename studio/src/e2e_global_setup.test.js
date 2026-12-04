// global-setup.js's choice of temp folders to remove (#1595): only
// Playwright's own, and only ones no run can still be using.
import { test, expect } from 'vitest';
import { staleRunFolders } from '../tests/e2e/global-setup.js';

const HOUR = 60 * 60 * 1000;
const now = 100 * HOUR;

test('removes only Playwright folders older than six hours', () => {
  const entries = [
    { name: 'playwright-artifacts-old', mtimeMs: now - 7 * HOUR },
    { name: 'playwright_chromiumdev_profile-old', mtimeMs: now - 24 * HOUR },
    { name: 'playwright-artifacts-running', mtimeMs: now - HOUR },
    { name: 'dod_test_old', mtimeMs: now - 24 * HOUR },
    { name: 'my-playwright-artifacts-x', mtimeMs: now - 24 * HOUR },
  ];
  expect(staleRunFolders(entries, now)).toEqual(['playwright-artifacts-old', 'playwright_chromiumdev_profile-old']);
});
