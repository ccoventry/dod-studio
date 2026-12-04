import { describe, it, expect } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';

// A spec that loads the real app (`goto('/index.html'`) must wait for main.js's
// async boot with `waitForBoot(page)` before it acts, or it clicks on a page
// whose listeners don't exist yet (#1511, #1523). Nothing else stopped the next
// spec from leaving the call out (#1625). A test that must not wait says why in
// a `no-waitForBoot:` comment inside it (app-boot.spec.js's "scripts never
// arrive" test: the boot never finishes there).
const LOADS_APP = /goto\(\s*['"`]\/index\.html/;
const OPT_OUT = 'no-waitForBoot:';

/**
 * The blocks of a spec file that load the real app and neither call
 * `waitForBoot` nor carry the opt-out comment. A block runs from one
 * top-level `test(...)` / `test.xxx(...)` / function to the next, so a helper
 * that does the `goto` for several tests is checked on its own.
 */
export function blocksMissingBootWait(source) {
  return source
    .split(/^(?=[ \t]*(?:test[.(]|async function |function |export |const \w+ = async ))/m)
    .filter((block) => LOADS_APP.test(block))
    .filter((block) => !block.includes('waitForBoot(') && !block.includes(OPT_OUT))
    .map((block) => block.split('\n', 1)[0].trim());
}

describe('e2e specs that load the real app', () => {
  it('wait for its boot after every goto', () => {
    const dir = new URL('../tests/e2e/', import.meta.url);
    const offenders = [];
    for (const name of readdirSync(dir).filter((n) => n.endsWith('.spec.js'))) {
      for (const first of blocksMissingBootWait(readFileSync(new URL(name, dir), 'utf8'))) {
        offenders.push(`${name}: ${first}`);
      }
    }
    expect(offenders, 'call waitForBoot(page) after goto, or say why not with a no-waitForBoot: comment').toEqual([]);
  });

  it('is told apart from a spec that does wait, or says why it does not', () => {
    const waits = "test('a', async ({ page }) => {\n  await page.goto('/index.html');\n  await waitForBoot(page);\n});\n";
    const forgets = "test('b', async ({ page }) => {\n  await page.goto('/index.html');\n});\n";
    const explains = "test('c', async ({ page }) => {\n  // no-waitForBoot: it never finishes\n  await page.goto('/index.html');\n});\n";
    const harness = "test('d', async ({ page }) => {\n  await page.goto('/tests/e2e/blender.html');\n});\n";
    const helper = "async function openDialog(page) {\n  await page.goto('/index.html');\n}\ntest('e', async ({ page }) => {\n  await waitForBoot(page);\n});\n";
    expect(blocksMissingBootWait(waits + forgets + explains + harness)).toEqual(["test('b', async ({ page }) => {"]);
    // An indented test inside a describe is a block of its own.
    expect(blocksMissingBootWait(`test.describe('x', () => {\n  ${forgets.replace(/\n/g, '\n  ')}\n  ${waits.replace(/\n/g, '\n  ')}\n});\n`)).toHaveLength(1);
    // A wait in a later test does not cover a helper's goto.
    expect(blocksMissingBootWait(helper)).toEqual(['async function openDialog(page) {']);
  });
});
