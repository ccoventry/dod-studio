import { describe, it, expect } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';

// A spec that loads the real app must wait for main.js's async boot with
// `waitForBoot(page)` before it acts, or it clicks on a page whose listeners
// don't exist yet (#1511, #1523). Nothing else stopped the next spec from
// leaving the call out (#1625). A test that must not wait says why in a
// `no-waitForBoot:` comment inside it (app-boot.spec.js's "scripts never
// arrive" test: the boot never finishes there).
//
// The check reads the text, not the calls: a block that names `/index.html`
// (any quote style, or a full address) or goes to `'/'`, which Vite serves as
// index.html, loads the app, however its `goto` is spelled or wrapped.
const LOADS_APP = /\/index\.html|goto\(\s*['"`]\/['"`]\s*[,)]/g;
const OPT_OUT = 'no-waitForBoot:';
const E2E_DIR = new URL('../tests/e2e/', import.meta.url);

/** `source` without its `//` and block comments, so a comment can't count as a call. */
function withoutComments(source) {
  return source.replace(/\/\*[\s\S]*?\*\//g, '').replace(/(^|[^:'"`])\/\/.*$/gm, '$1');
}

/**
 * The first lines of the blocks of `source` that load the real app more often
 * than they call `waitForBoot`, and carry no opt-out comment. A block runs
 * from one `test(...)` (indented or not), top-level function or top-level
 * `const`/`let` to the next, so a helper's `goto` is checked on its own.
 */
function blocksMissingBootWait(source) {
  return source
    .split(/^(?=[ \t]*test[.(]|(?:async )?function |export |(?:const|let) \w+ = )/m)
    .filter((block) => {
      if (block.includes(OPT_OUT)) return false;
      const code = withoutComments(block);
      const loads = (code.match(LOADS_APP) ?? []).length;
      const waits = (code.match(/waitForBoot\(/g) ?? []).length;
      return loads > waits;
    })
    .map((block) => block.split('\n', 1)[0].trim());
}

/** Every `.js` file under `dir` (relative paths), leaving out the IPC mocks. */
function jsFilesUnder(dir, prefix = '') {
  return readdirSync(new URL(prefix, dir), { withFileTypes: true }).flatMap((entry) => {
    if (entry.isDirectory()) return entry.name === 'mocks' ? [] : jsFilesUnder(dir, `${prefix}${entry.name}/`);
    return entry.name.endsWith('.js') ? [`${prefix}${entry.name}`] : [];
  });
}

const waits = "test('a', async ({ page }) => {\n  await page.goto('/index.html');\n  await waitForBoot(page);\n});\n";
const forgets = "test('b', async ({ page }) => {\n  await page.goto('/index.html');\n});\n";
const first = (source) => blocksMissingBootWait(source);

describe('e2e specs that load the real app', () => {
  it('wait for its boot after every goto', () => {
    const offenders = [];
    for (const name of jsFilesUnder(E2E_DIR)) {
      for (const line of blocksMissingBootWait(readFileSync(new URL(name, E2E_DIR), 'utf8'))) {
        offenders.push(`${name}: ${line}`);
      }
    }
    expect(offenders, 'call waitForBoot(page) after goto, or say why not with a no-waitForBoot: comment').toEqual([]);
  });

  it('are told apart from a test that waits', () => {
    expect(first(waits)).toEqual([]);
    expect(first(forgets)).toEqual(["test('b', async ({ page }) => {"]);
  });

  it('may say why they do not wait', () => {
    const explains = "test('c', async ({ page }) => {\n  // no-waitForBoot: it never finishes\n  await page.goto('/index.html');\n});\n";
    expect(first(explains)).toEqual([]);
  });

  it('are not mixed up with a harness page', () => {
    expect(first("test('d', async ({ page }) => {\n  await page.goto('/tests/e2e/blender.html');\n});\n")).toEqual([]);
  });

  it('count an indented test inside a describe as a block of its own', () => {
    const indent = (text) => text.replace(/^/gm, '  ');
    expect(first(`test.describe('x', () => {\n${indent(forgets)}${indent(waits)}});\n`)).toHaveLength(1);
  });

  it('are found through a helper that takes the address', () => {
    const helper = "async function load(page, url) {\n  await page.goto(url);\n}\n";
    expect(first(`${helper}test('e', async ({ page }) => {\n  await load(page, '/index.html');\n});\n`)).toHaveLength(1);
    // A wait in a later test does not cover a helper's own goto.
    expect(first("async function openDialog(page) {\n  await page.goto('/index.html');\n}\ntest('f', async ({ page }) => {\n  await waitForBoot(page);\n});\n"))
      .toEqual(['async function openDialog(page) {']);
  });

  it('are found whichever way the address is spelled', () => {
    for (const goto of ["page.goto('/')", "page.goto(\"/index.html\")", 'page.goto(`/index.html`)', "page.goto('http://localhost:5183/index.html')"]) {
      expect(first(`test('g', async ({ page }) => {\n  await ${goto};\n});\n`), goto).toHaveLength(1);
    }
  });

  it('are found after an arrow helper that follows a test which waits', () => {
    expect(first(`${waits}const open = (page) => page.goto('/index.html');\n`)).toEqual(["const open = (page) => page.goto('/index.html');"]);
  });

  it('need one wait for each load, not one for the test', () => {
    expect(first("test('h', async ({ page }) => {\n  await page.goto('/index.html');\n  await waitForBoot(page);\n  await page.goto('/index.html');\n});\n")).toHaveLength(1);
  });

  it('do not count a wait that only a comment mentions', () => {
    expect(first("test('i', async ({ page }) => {\n  await page.goto('/index.html'); // waitForBoot(page) comes later\n});\n")).toHaveLength(1);
  });
});
