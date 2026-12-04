// global-setup.js's choice of temp folders to remove (#1595): only
// Playwright's own, and only ones no run can still be using.
import { test, expect } from 'vitest';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { staleRunFolders, newestChangeMs, listRunFolders } from '../tests/e2e/global-setup.js';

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

/** A Playwright-named folder under a fresh temp folder, `ageHours` old, with a file inside `fileAgeHours` old. */
function runFolderWithFile(root, name, ageHours, fileAgeHours) {
  const folder = path.join(root, name);
  fs.mkdirSync(path.join(folder, 'Default'), { recursive: true });
  const file = path.join(folder, 'Default', 'Cookies');
  fs.writeFileSync(file, 'x');
  const at = (hours) => new Date(Date.now() - hours * HOUR);
  fs.utimesSync(file, at(fileAgeHours), at(fileAgeHours));
  fs.utimesSync(path.join(folder, 'Default'), at(ageHours), at(ageHours));
  fs.utimesSync(folder, at(ageHours), at(ageHours));
}

test('keeps an old folder a browser still writes inside, removes one nothing touched (#1625)', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'dod-global-setup-'));
  try {
    runFolderWithFile(root, 'playwright_chromiumdev_profile-open', 48, 0.1);
    runFolderWithFile(root, 'playwright_chromiumdev_profile-left', 48, 47);
    const entries = listRunFolders(root, Date.now());
    expect(staleRunFolders(entries, Date.now())).toEqual(['playwright_chromiumdev_profile-left']);
    expect(newestChangeMs(path.join(root, 'playwright_chromiumdev_profile-open'), Date.now() - 6 * HOUR)).toBeGreaterThan(Date.now() - HOUR);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('a file dated in the future does not keep a leaked folder for good (#1625)', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'dod-global-setup-'));
  try {
    runFolderWithFile(root, 'playwright-artifacts-bad-date', 48, -24);
    expect(staleRunFolders(listRunFolders(root, Date.now()), Date.now())).toEqual(['playwright-artifacts-bad-date']);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('a folder that is not there, or an empty one, does not stop the walk (#1625)', () => {
  expect(newestChangeMs(path.join(os.tmpdir(), 'dod-global-setup-never-made'), 0)).toBe(0);
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'dod-global-setup-'));
  try {
    fs.mkdirSync(path.join(root, 'playwright-artifacts-empty'));
    expect(listRunFolders(root, Date.now()).map((e) => e.name)).toEqual(['playwright-artifacts-empty']);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});
