import { describe, it, expect, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

import { HELP_LINKS } from './help_links.js';

// The wiki is built from docs/wiki/, so a page renamed or removed there would leave a
// Help entry, or a link on another page, that opens nothing (#1014).
const WIKI = new URL('../../docs/wiki/', import.meta.url);
const read = (file) => readFileSync(fileURLToPath(new URL(file, WIKI)), 'utf8');
const files = readdirSync(fileURLToPath(WIKI)).filter((f) => f.endsWith('.md') && f !== 'README.md');
// build_wiki.py makes the Commands page from docs/dodstudio_commands.md.
const pages = [...files.map((f) => f.replace(/\.md$/, '')), 'Commands'];

/** The wiki pages a page links to: a bare name, as the wiki writes its own links. */
function linkedPages(markdown) {
  return [...markdown.matchAll(/\]\(([\w-]+)(?:#[\w-]*)?\)/g)].map((m) => m[1]);
}

describe('the online help pages', () => {
  it('has a wiki page for every Help entry', () => {
    const opened = HELP_LINKS.map(({ url }) => url.split('/wiki/')[1]);
    expect(opened).toEqual(['Guide', 'Commands']);
    expect(opened.filter((page) => !pages.includes(page))).toEqual([]);
  });

  it('links every page from the wiki front page', () => {
    const linked = linkedPages(read('Home.md'));
    expect(pages.filter((page) => page !== 'Home' && !linked.includes(page))).toEqual([]);
  });

  it('links only to wiki pages that exist', () => {
    const broken = files.flatMap((file) => (
      linkedPages(read(file)).filter((page) => !pages.includes(page)).map((page) => `${file}: ${page}`)
    ));
    expect(broken).toEqual([]);
  });
});
