// Runs once before the e2e suite (#1595). Playwright keeps each run's
// artifacts and Chromium profiles in the system temp folder
// (`playwright-artifacts-*`, `playwright_chromiumdev_profile-*`) and removes
// them when the run ends, but a run that is stopped or crashes leaves them
// there for good: 160 had piled up on one developer's machine. This removes
// the ones old enough that no run still uses them. CI's runners are thrown
// away after each run, so this matters only on a developer's machine.
//
// The two name prefixes are Playwright's own, checked against @playwright/test
// 1.62.1 (#1625). A Playwright upgrade can rename them, and then this clean-up
// silently does nothing: when `package-lock.json` moves off 1.62.1, list the
// temp folder after a run and compare.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const PREFIXES = ['playwright-artifacts-', 'playwright_chromiumdev_profile-'];
// Older than any run: another checkout's suite may be running beside this one.
const STALE_AFTER_MS = 6 * 60 * 60 * 1000;

/** The names in `entries` (`{ name, mtimeMs }`) that a stopped run left. */
export function staleRunFolders(entries, now) {
  return entries
    .filter((e) => PREFIXES.some((p) => e.name.startsWith(p)) && now - e.mtimeMs > STALE_AFTER_MS)
    .map((e) => e.name);
}

/**
 * When something under `dir` last changed, in milliseconds. A folder's own
 * time moves only when an entry is added or removed directly inside it, so a
 * browser left open for days (`--ui`, a Playwright MCP browser, CDP
 * automation) keeps writing inside its profile while the folder itself looks
 * old. Stops at the first entry newer than `recentAfterMs`: that is all the
 * caller needs to know. An entry that vanishes or can't be read while walking
 * is skipped.
 */
export function newestChangeMs(dir, recentAfterMs) {
  let newest = 0;
  const pending = [dir];
  while (pending.length > 0) {
    const current = pending.pop();
    let children = [];
    try {
      children = fs.readdirSync(current, { withFileTypes: true });
    } catch {
      continue;
    }
    for (const child of children) {
      const full = path.join(current, child.name);
      try {
        newest = Math.max(newest, fs.statSync(full).mtimeMs);
      } catch {
        continue; // Gone between the listing and the stat.
      }
      if (newest > recentAfterMs) return newest;
      if (child.isDirectory()) pending.push(full);
    }
  }
  return newest;
}

/** One `{ name, mtimeMs }` per Playwright folder in `dir`; one that vanishes mid-listing is left out alone. */
export function listRunFolders(dir, now) {
  const entries = [];
  for (const d of fs.readdirSync(dir, { withFileTypes: true })) {
    if (!d.isDirectory() || !PREFIXES.some((p) => d.name.startsWith(p))) continue;
    const full = path.join(dir, d.name);
    try {
      const own = fs.statSync(full).mtimeMs;
      entries.push({ name: d.name, mtimeMs: Math.max(own, newestChangeMs(full, now - STALE_AFTER_MS)) });
    } catch {
      // Removed between the listing and the stat: nothing to clean up there.
    }
  }
  return entries;
}

export default function globalSetup() {
  const dir = os.tmpdir();
  let entries = [];
  try {
    entries = listRunFolders(dir, Date.now());
  } catch {
    return; // An unreadable temp folder is no reason to stop the suite.
  }
  const stale = staleRunFolders(entries, Date.now());
  for (const name of stale) {
    try {
      fs.rmSync(path.join(dir, name), { recursive: true, force: true });
    } catch {
      // Still in use or locked: the next run tries again.
    }
  }
  if (stale.length > 0) console.log(`[e2e] removed ${stale.length} folder(s) a stopped Playwright run left in ${dir}`);
}
