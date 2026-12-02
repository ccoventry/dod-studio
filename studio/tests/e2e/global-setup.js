// Runs once before the e2e suite (#1595). Playwright keeps each run's
// artifacts and Chromium profiles in the system temp folder
// (`playwright-artifacts-*`, `playwright_chromiumdev_profile-*`) and removes
// them when the run ends, but a run that is stopped or crashes leaves them
// there for good: 160 had piled up on one developer's machine. This removes
// the ones old enough that no run still uses them. CI's runners are thrown
// away after each run, so this matters only on a developer's machine.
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

export default function globalSetup() {
  const dir = os.tmpdir();
  let entries = [];
  try {
    entries = fs.readdirSync(dir, { withFileTypes: true })
      .filter((d) => d.isDirectory() && PREFIXES.some((p) => d.name.startsWith(p)))
      .map((d) => ({ name: d.name, mtimeMs: fs.statSync(path.join(dir, d.name)).mtimeMs }));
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
