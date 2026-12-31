// A key written twice in one object of the text catalogs: the later one wins
// without a word, and the first text is never shown (the Overviews tab's
// "Show" heading read "Map title").
import { describe, it, expect } from 'vitest';
import { readdirSync, readFileSync } from 'node:fs';
import { parseAst } from 'vite';

const FOLDER = new URL('./strings/', import.meta.url);

/** Every key that an object in `code` holds twice. */
function doubledKeys(code) {
  const doubled = [];
  const visit = (node) => {
    if (Array.isArray(node)) { node.forEach(visit); return; }
    if (!node || typeof node !== 'object') return;
    if (node.type === 'ObjectExpression') {
      const seen = new Set();
      for (const { key, computed } of node.properties) {
        if (!key || computed) continue; // A spread, or a name worked out as it runs.
        const name = key.name ?? String(key.value);
        if (seen.has(name)) doubled.push(name);
        seen.add(name);
      }
    }
    Object.values(node).forEach(visit);
  };
  visit(parseAst(code).body);
  return doubled;
}

describe('text catalogs', () => {
  it('finds a key written twice in one object, not in two', () => {
    expect(doubledKeys("export const A = { ONE: 'a', IN: { ONE: 'b' }, ONE: 'c' };")).toEqual(['ONE']);
  });

  it.each(readdirSync(FOLDER).filter((name) => name.endsWith('.js')))('%s has no key twice in one object', (name) => {
    expect(doubledKeys(readFileSync(new URL(name, FOLDER), 'utf8'))).toEqual([]);
  });
});
