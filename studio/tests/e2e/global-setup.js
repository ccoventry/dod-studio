// Runs once before the e2e suite (#1595). Playwright keeps each run's
// artifacts and Chromium profiles in the system temp folder
// (`playwright-artifacts-*`, `playwright_chromiumdev_profile-*`) and removes
// them when the run ends, but a run that is stopped or crashes leaves them
// there for good: 160 had piled up on one developer's machine. This removes
// the ones old enough that no run still uses them. CI's runners are thrown
// away after each run, so this matters only on a developer's machine.
//
// The two name prefixes are Playwright's own, checked against the
// @playwright/test version below (#1625). A Playwright upgrade can rename them,
// and then this clean-up silently does nothing: `src/e2e_tooling_pins.test.js`
// fails when `package-lock.json` moves off it, so list the temp folder after a
// run, compare, and update the constant.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { counted } from '../../src/plural.js';

export const CHECKED_PLAYWRIGHT = '1.62.1';
const PREFIXES = ['playwright-artifacts-', 'playwright_chromiumdev_profile-'];
// Older than any run: another checkout's suite may be running beside this one.
const STALE_AFTER_MS = 6 * 60 * 60 * 1000;
// A file time this far ahead of the clock is a bad date (a clock set back, a
// copied file), not a sign of a running browser.
const CLOCK_SKEW_MS = 60 * 1000;

/** `mtimeMs`, or 0 when it is dated later than `nowMs` allows: a future date must not keep a folder for good. */
function believableTime(mtimeMs, nowMs) {
  return mtimeMs > nowMs + CLOCK_SKEW_MS ? 0 : mtimeMs;
}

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
 * is skipped, and one dated in the future (`nowMs` is the clock) is ignored.
 */
export function newestChangeMs(dir, recentAfterMs, nowMs = Date.now()) {
  let newest = 0;
  const pending = [dir];
  while (pending.length > 0) {
    const current = pending.pop();
    let children = [];
    try {
      children = fs.readdirSync(current, { withFileTypes: true });
    } catch {
      continue; // a folder gone or locked mid-walk has nothing newer to offer
    }
    for (const child of children) {
      const full = path.join(current, child.name);
      try {
        newest = Math.max(newest, believableTime(fs.statSync(full).mtimeMs, nowMs));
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
      const own = believableTime(fs.statSync(full).mtimeMs, now);
      entries.push({ name: d.name, mtimeMs: Math.max(own, newestChangeMs(full, now - STALE_AFTER_MS, now)) });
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
  if (stale.length > 0) console.log(`[e2e] removed ${counted(stale.length, 'folder', 'folders')} a stopped Playwright run left in ${dir}`);
}
