// The web analyzer (web-analyzer/www) draws its report with Studio's modules
// and stylesheets (#238). Vite's build catches a missing module or export, and
// tests/web/site.spec.js runs the built site; these catch, with no build, the
// Studio changes that would leave the site building but broken.
import { describe, it, expect } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const src = path.dirname(fileURLToPath(import.meta.url));
const www = path.resolve(src, '..', '..', 'web-analyzer', 'www');
const read = (file) => fs.readFileSync(file, 'utf8');

/** What a module imports, in any quote style. Backticks only in `import(...)`,
 *  the one place they are valid: comments write "from `x`". */
function importsOf(source) {
  const found = source.matchAll(/\b(?:from|import)\s*\(?\s*(['"])([^'"]+)\1|\bimport\s*\(\s*`([^`]+)`/g);
  return [...found].map((m) => m[2] ?? m[3]);
}

/** The classes a module puts on elements: in `class="..."` or `class='...'`, a
 *  `${...}` inside it included, through `className`, `classList` or
 *  `setAttribute`. Words of a `${...}` that are no class come along; nothing is
 *  styled by them. A class held in a constant (`class="${cls}"`) is not seen:
 *  only the constant's name is in the text. */
function classesDrawnBy(source) {
  const lists = [
    ...source.matchAll(/class="([^"]*)"/g),
    ...source.matchAll(/class='([^']*)'/g),
    ...source.matchAll(/setAttribute\(\s*['"]class['"]\s*,([^)]*)\)/g),
    ...source.matchAll(/className\s*\+?=\s*([^;\n]*)/g),
    ...source.matchAll(/classList\.(?:add|toggle|replace)\(([^)]*)\)/g),
  ];
  return lists.flatMap((m) => m[1].match(/[\w-]+/g) ?? []);
}

const noComments = (css) => css.replace(/\/\*[\s\S]*?\*\//g, '');
const SHARED_CSS = ['base.css', 'analyzer_report.css'].map((f) => path.join(src, f));
const SITE_CSS = [...SHARED_CSS, path.join(www, 'styles.css')];

/** Every file the site's page loads, following relative imports, and the
 *  packages they name. www/pkg is the generated wasm bindings. */
function siteModules() {
  const files = new Set();
  const packages = new Set();
  const queue = ['main.js', 'analyzer_worker.js'].map((f) => path.join(www, f));
  while (queue.length) {
    const file = queue.pop();
    if (files.has(file)) continue;
    files.add(file);
    for (const target of importsOf(read(file))) {
      if (!target.startsWith('.')) packages.add(target);
      else if (!target.startsWith('./pkg/')) queue.push(path.resolve(path.dirname(file), target));
    }
  }
  return { files: [...files], packages: [...packages] };
}

describe('the modules the web analyzer loads', () => {
  const { files, packages } = siteModules();

  it("include Studio's report", () => {
    expect(files).toContain(path.join(src, 'analyzer_report.js'));
  });

  it('never reach Tauri, which a browser page does not have', () => {
    expect(packages).toEqual([]);
    expect(files.map((f) => path.basename(f))).not.toContain('ipc_bridge.js');
  });

  it("draw no class whose style is only in Studio's own styles.css", () => {
    const classesIn = (css) => new Set([...noComments(css).matchAll(/\.([a-z][\w-]*)/gi)].map((m) => m[1]));
    const shared = classesIn(SITE_CSS.map(read).join('\n'));
    const studioOnly = [...classesIn(read(path.join(src, 'styles.css')))].filter((c) => !shared.has(c));
    const drawn = new Set(files.flatMap((f) => classesDrawnBy(read(f))));
    expect(drawn).toContain('analyzer-summary-grid');
    expect(studioOnly.filter((c) => drawn.has(c)), 'move the rule to analyzer_report.css').toEqual([]);
  });

  it('use no theme colour that only styles.css defines', () => {
    const defined = new Set([...noComments(SITE_CSS.map(read).join('\n')).matchAll(/(--[\w-]+)\s*:/g)].map((m) => m[1]));
    const used = [...SITE_CSS, ...files].flatMap((f) => [...read(f).matchAll(/var\((--[\w-]+)/g)].map((m) => m[1]));
    expect(used).toContain('--text-muted');
    expect(used.filter((token) => !defined.has(token)), 'define it in base.css').toEqual([]);
  });
});

describe('what these checks read from a source file', () => {
  it('finds an import in any quote style', () => {
    const source = `import a from './a.js';\nimport { b } from "./b.js";\nimport "./c.js";\nexport { d } from './d.js';\nawait import("./e.js");\nawait import(\`./f.js\`);`;
    expect(importsOf(source)).toEqual(['./a.js', './b.js', './c.js', './d.js', './e.js', './f.js']);
  });

  it('finds a class however it is set', () => {
    const source = "x.innerHTML = `<p class=\"one two ${on ? 'three' : ''}\">`;\nx.className = 'four';\nx.classList.add('five', 'six');\nx.classList.toggle(\"seven\", on);\nx.innerHTML = `<p class='eight'>`;\nx.setAttribute('class', 'nine');";
    expect(classesDrawnBy(source)).toEqual(expect.arrayContaining(['one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine']));
  });
});

describe("the web analyzer's tabs", () => {
  /** `[tab, label]` of each report tab button in a page. */
  const tabsIn = (html) => [...html.matchAll(/<button[^>]*data-subtab="([^"]+)"[^>]*>([^<]*)</g)].map((m) => [m[1], m[2]]);
  // The Kill Map draws on an overview image from the player's own install.
  const STUDIO_ONLY = ['kill-map'];

  it("are Studio's, in its order and words, without the ones that need an install", () => {
    const studio = tabsIn(read(path.join(src, '..', 'index.html')));
    expect(studio.map(([tab]) => tab)).toEqual(expect.arrayContaining(STUDIO_ONLY));
    expect(tabsIn(read(path.join(www, 'index.html')))).toEqual(studio.filter(([tab]) => !STUDIO_ONLY.includes(tab)));
  });
});
