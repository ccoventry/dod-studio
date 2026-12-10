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

const IMPORT_RE = /\bfrom\s+'([^']+)'|\bimport\s*\(?\s*'([^']+)'/g;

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
    for (const [, from, bare] of read(file).matchAll(IMPORT_RE)) {
      const target = from ?? bare;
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
    const classesIn = (css) => new Set([...css.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/\.([a-z][\w-]*)/gi)].map((m) => m[1]));
    const shared = classesIn(read(path.join(src, 'base.css')) + read(path.join(src, 'analyzer_report.css')) + read(path.join(www, 'styles.css')));
    const studioOnly = [...classesIn(read(path.join(src, 'styles.css')))].filter((c) => !shared.has(c));
    const drawn = new Set(files.flatMap((f) => [...read(f).matchAll(/class="([^"]*)"/g)]).flatMap((m) => m[1].split(/\s+/)));
    expect(drawn).toContain('analyzer-summary-grid');
    expect(studioOnly.filter((c) => drawn.has(c)), 'move the rule to analyzer_report.css').toEqual([]);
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
