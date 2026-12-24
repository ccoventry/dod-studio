import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { CHECKED_PLAYWRIGHT } from '../tests/e2e/global-setup.js';

// Values the e2e tooling copies from elsewhere, each checked here so a change
// at the source fails a test instead of leaving a stale copy (coding
// standards, section 6; #1625).
const read = (relative) => readFileSync(new URL(relative, import.meta.url), 'utf8');

describe('e2e tooling', () => {
  it('waits for the boot as long as the page itself does before it gives up', () => {
    const deadline = Number(/DEADLINE_MS = (\d+)/.exec(read('../public/boot_watchdog.js'))?.[1]);
    const timeout = Number(/BOOT_TIMEOUT_MS = (\d+)/.exec(read('../tests/e2e/fixtures.js'))?.[1]);
    expect(deadline).toBeGreaterThan(0);
    expect(timeout, 'fixtures.js BOOT_TIMEOUT_MS must equal boot_watchdog.js DEADLINE_MS').toBe(deadline);
  });

  it("cleans up temp folders by the names of the Playwright it was checked against", () => {
    const lock = JSON.parse(read('../package-lock.json'));
    expect(
      lock.packages['node_modules/@playwright/test'].version,
      "Playwright changed: recheck the temp folder names in tests/e2e/global-setup.js (PREFIXES) against a run's leftovers, then update CHECKED_PLAYWRIGHT",
    ).toBe(CHECKED_PLAYWRIGHT);
  });
});
