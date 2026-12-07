import { describe, it, expect } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

// No unused exports (docs/coding_standards.md section 7, #1809): a name a
// module exports is read by some other file (a module, a test, an e2e spec or
// the web analyzer's copied frontend), or it is not exported. A name only the
// module itself uses loses its `export`; a name nothing uses is deleted. A
// word match in another file is the test, so a name that merely appears in a
// comment elsewhere passes: this catches the clear cases, not every one.
const SRC = path.dirname(fileURLToPath(import.meta.url));
const OTHER_ROOTS = [path.join(SRC, '..', 'tests'), path.join(SRC, '..', '..', 'web-analyzer', 'www')];

function jsFilesIn(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    if (e.name === 'node_modules') return [];
    const p = path.join(dir, e.name);
    if (e.isDirectory()) return jsFilesIn(p);
    return /\.(js|mjs|html)$/.test(e.name) ? [p] : [];
  });
}

const EXPORT_RE = /^export\s+(?:async\s+)?(?:function\*?|const|let|var|class)\s+([A-Za-z0-9_$]+)/gm;

describe('studio/src exports', () => {
  it('every exported name is read by another file', () => {
    const srcFiles = readdirSync(SRC).filter((f) => f.endsWith('.js')).map((f) => path.join(SRC, f));
    const texts = new Map([...srcFiles, ...OTHER_ROOTS.flatMap(jsFilesIn)].map((f) => [f, readFileSync(f, 'utf8')]));
    const unused = [];
    for (const file of srcFiles) {
      if (file.endsWith('.test.js')) continue;
      for (const [, name] of texts.get(file).matchAll(EXPORT_RE)) {
        const word = new RegExp(`(?<![A-Za-z0-9_$])${name.replace(/\$/g, '\\$')}(?![A-Za-z0-9_$])`);
        const used = [...texts].some(([other, text]) => other !== file && word.test(text));
        if (!used) unused.push(`${path.basename(file)}: ${name}`);
      }
    }
    expect(unused).toEqual([]);
  });
});
