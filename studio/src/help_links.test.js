import { describe, it, expect, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));

import { HELP_LINKS } from './help_links.js';

// The wiki is built from docs/wiki/ (build_wiki.py, which refuses a link to a page that
// isn't there), so a page renamed or removed there would leave a Help entry that opens
// nothing (#1014).
const inWiki = (file) => fileURLToPath(new URL(`../../docs/wiki/${file}`, import.meta.url));
// build_wiki.py writes the Commands page itself, around these words.
const sourceOf = (page) => (page === 'Commands' ? 'commands/_index.md' : `${page}.md`);

describe('the online help pages', () => {
  it('has a wiki page for every Help entry', () => {
    const opened = HELP_LINKS.map(({ url }) => url.split('/wiki/')[1]);
    expect(opened).toEqual(['Guide', 'Commands']);
    expect(opened.filter((page) => !existsSync(inWiki(sourceOf(page))))).toEqual([]);
  });

  it('links the commands and every page written by hand from the wiki front page', () => {
    const home = readFileSync(inWiki('Home.md'), 'utf8');
    const pages = readdirSync(inWiki('')).filter((f) => f.endsWith('.md') && !['Home.md', 'README.md'].includes(f));
    expect(pages).toContain('Guide.md');
    expect([...pages, 'Commands.md'].filter((f) => !home.includes(`](${f.replace(/\.md$/, '')})`))).toEqual([]);
  });
});
