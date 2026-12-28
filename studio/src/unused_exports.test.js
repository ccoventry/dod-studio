import { describe, it, expect } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

// No unused exports (docs/coding_standards.md section 7, #1809): a name a
// module exports is read by some other file (a module, a test, an e2e spec or
// the web analyzer's page), or it is not exported. A name only the
// module itself uses loses its `export`; a name nothing uses is deleted. A
// word match in another file is the test, so a name that merely appears in a
// comment elsewhere passes: this catches the clear cases, not every one.
// Covers `export function/const/let/var/class` and `export { a, b }` lists
// (also `export { a } from '...'`), in src/ and its subfolders except
// test_fixtures/. `export default` is not used in this codebase.
const SRC = path.dirname(fileURLToPath(import.meta.url));
const OTHER_ROOTS = [path.join(SRC, '..', 'tests'), path.join(SRC, '..', '..', 'web-analyzer', 'www')];

function jsFilesIn(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    if (e.name === 'node_modules' || e.name === 'test_fixtures') return [];
    const p = path.join(dir, e.name);
    if (e.isDirectory()) return jsFilesIn(p);
    return /\.(js|mjs|html)$/.test(e.name) ? [p] : [];
  });
}

const EXPORT_RE = /^export\s+(?:async\s+)?(?:function\*?|const|let|var|class)\s+([A-Za-z0-9_$]+)/gm;
const EXPORT_LIST_RE = /^export\s*\{([^}]*)\}/gm;

function exportedNames(text) {
  const names = [...text.matchAll(EXPORT_RE)].map((m) => m[1]);
  for (const [, list] of text.matchAll(EXPORT_LIST_RE)) {
    for (const item of list.split(',')) {
      const name = item.trim().split(/\s+as\s+/).pop();
      if (name) names.push(name);
    }
  }
  return names;
}

describe('studio/src exports', () => {
  it('every exported name is read by another file', () => {
    const srcFiles = jsFilesIn(SRC).filter((f) => f.endsWith('.js'));
    const texts = new Map([...srcFiles, ...OTHER_ROOTS.flatMap(jsFilesIn)].map((f) => [f, readFileSync(f, 'utf8')]));
    // Each file is split into its words once: searching every file for every
    // name took most of Vitest's five seconds, and all of them on a busy PC.
    const words = new Map([...texts].map(([file, text]) => [file, new Set(text.match(/[A-Za-z0-9_$]+/g))]));
    const unused = [];
    for (const file of srcFiles) {
      if (file.endsWith('.test.js')) continue;
      for (const name of exportedNames(texts.get(file))) {
        const used = [...words].some(([other, inFile]) => other !== file && inFile.has(name));
        if (!used) unused.push(`${path.basename(file)}: ${name}`);
      }
    }
    expect(unused).toEqual([]);
  });
});
