import { describe, it, expect } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';

// CI deals the page tests out one by one to several jobs
// (.github/scripts/e2e_shard.py), so the tests of one file run apart. One that
// needs another to run before it, or a file's shared set-up to run once, would
// pass here and fail there.
const NEEDS_COMPANY = /\.serial\b|\bmode:\s*['"`](?:serial|default)['"`]|\b(?:beforeAll|afterAll)\s*\(/;
const E2E_DIR = new URL('../tests/e2e/', import.meta.url);

const withoutComments = (source) => source.replace(/\/\*[\s\S]*?\*\//g, '').replace(/(^|[^:'"`])\/\/.*$/gm, '$1');

describe('page tests stand alone', () => {
  it('no spec needs its tests kept together', () => {
    const specs = readdirSync(E2E_DIR).filter((name) => name.endsWith('.spec.js'));
    expect(specs.length).toBeGreaterThan(100);
    const kept = specs.filter((name) => NEEDS_COMPANY.test(withoutComments(readFileSync(new URL(name, E2E_DIR), 'utf8'))));
    expect(kept).toEqual([]);
  });

  it('sees every way to ask for it', () => {
    for (const text of ["test.describe.serial('a', () => {", "configure({ mode: 'serial' })", 'test.beforeAll(async () => {', 'test.afterAll (']) {
      expect(NEEDS_COMPANY.test(text), text).toBe(true);
    }
    expect(NEEDS_COMPANY.test("test.beforeEach(async ({ page }) => {")).toBe(false);
  });
});
