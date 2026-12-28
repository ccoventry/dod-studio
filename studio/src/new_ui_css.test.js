import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';

const read = (file) => readFileSync(new URL(`./${file}`, import.meta.url), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');

/** Every selector of a stylesheet, those inside @media too. */
function selectors(css) {
  return [...css.matchAll(/([^{}]+)\{/g)]
    .flatMap((m) => m[1].split(/,(?![^(]*\))/)) // not the commas in :is(a, b)
    .map((s) => s.trim())
    .filter((s) => s && !s.startsWith('@'));
}

// With the new look off, none of its stylesheets may paint anything: its classes
// (`shell-…`, `demos-…`, `demo-card…`, `highlights-…`, `clips-…`, `clip-…`) are only in the page while it is on, and every rule on something of
// today's is under `new-ui`. The switch's own row is the one exception.
describe('the new look’s stylesheets touch nothing while it is off', () => {
  it('tokens.css sets everything under :root.new-ui', () => {
    expect([...new Set(selectors(read('tokens.css')))]).toEqual([':root.new-ui']);
  });

  it('new_ui.css', () => {
    const loose = selectors(read('new_ui.css')).filter((s) => !/^html\.new-ui\b/.test(s) && !/^\.shell-/.test(s));
    expect(loose).toEqual(['#new-ui-row .setting-switch']);
  });

  it('demos_page.css', () => {
    const loose = selectors(read('demos_page.css')).filter((s) => !/^html\.new-ui\b/.test(s) && !/^\.(demos-|demo-card)/.test(s));
    expect(loose).toEqual([]);
  });

  it('clips_page.css', () => {
    const loose = selectors(read('clips_page.css')).filter((s) => !/^html\.new-ui\b/.test(s) && !/^\.clips?-/.test(s));
    expect(loose).toEqual([]);
  });

  it('highlights_side.css', () => {
    const loose = selectors(read('highlights_side.css')).filter((s) => !/^html\.new-ui\b/.test(s) && !/^\.highlights-/.test(s));
    expect(loose).toEqual([]);
  });
});
