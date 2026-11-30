import { describe, it, expect } from 'vitest';
import {
  parseReleaseNotes, inlineSpans, releaseVersion, releasesForChannel, updatedSince, bundledNotesOrNull,
  notesOpenWithHeading,
} from './release_notes_view.js';

// The shape release_notes.py writes (v0.2.0's body, cut down).
const BODY = [
  'See assets below to download.',
  '',
  "## What's new",
  '',
  '### Capture',
  '- **Seek Between Clips:** a batch now plays your original demos',
  '  and jumps between clips.',
  '- Untick *Keep the Game Behind* to watch it.',
  '',
  '## Fixed',
  '',
  '- `ds_hud_deathmsg` keeps its size. (#710)',
  '',
  '<details><summary>All 3 pull requests</summary>',
  '',
  '- CI: cache from dev only (#346)',
  '- Docs: tidy (#649)',
  '',
  '</details>',
  '',
  '**Full diff:** https://github.com/ccoventry/dod-studio/compare/v0.1.4...4fa6e97',
].join('\r\n');

describe('parseReleaseNotes', () => {
  const { blocks, more } = parseReleaseNotes(BODY);

  it("drops the line for GitHub's page and the Full diff link", () => {
    expect(blocks[0]).toEqual({ type: 'heading', level: 2, text: "What's new" });
    expect(JSON.stringify(blocks)).not.toContain('See assets');
    expect(JSON.stringify(blocks)).not.toContain('Full diff');
  });

  it('keeps headings and bullets, joining a bullet carried onto the next line', () => {
    expect(blocks.map((b) => b.type)).toEqual(['heading', 'heading', 'list', 'heading', 'list']);
    expect(blocks[2].items).toEqual([
      '**Seek Between Clips:** a batch now plays your original demos and jumps between clips.',
      'Untick *Keep the Game Behind* to watch it.',
    ]);
  });

  it('folds the PR titles into "everything else"', () => {
    expect(more).toEqual({ summary: 'All 3 pull requests', items: ['CI: cache from dev only (#346)', 'Docs: tidy (#649)'], groups: [] });
    expect(JSON.stringify(blocks)).not.toContain('#346');
  });

  it('a body with no notes (v0.1.x) reads as empty', () => {
    expect(parseReleaseNotes('See assets below to download.')).toEqual({ blocks: [], more: null });
    expect(parseReleaseNotes(null)).toEqual({ blocks: [], more: null });
  });

  it('an experimental body: new section first, folded notes without the PR titles', () => {
    const body = [
      'Built from commit abc.', '',
      '## New since 0.2.1-15', '', '### New', '', '- Fresh (#5)', '',
      '<details><summary>Everything since v0.2.0</summary>', '',
      '### New', '', '- Fresh (#5)', '- Older (#2)', '',
      '### All 3 pull requests', '', '- Fresh title (#5)', '- CI (#3)', '- Older title (#2)', '',
      '</details>', '',
      '**Full diff:** https://example.test',
    ].join('\n');
    const { blocks: b, more: m } = parseReleaseNotes(body);
    expect(b[0]).toEqual({ type: 'heading', level: 2, text: 'New since 0.2.1-15' });
    expect(b[2]).toEqual({ type: 'list', items: ['Fresh (#5)'] });
    expect(m).toEqual({
      summary: 'Everything since v0.2.0',
      items: ['Fresh (#5)', 'Older (#2)'],
      groups: [{ heading: 'New', items: ['Fresh (#5)', 'Older (#2)'] }],
    });
  });

  it('leaves out HTML comments', () => {
    const { blocks: b } = parseReleaseNotes('## New\n<!-- note -->\n- A (#1)');
    expect(b).toEqual([{ type: 'heading', level: 2, text: 'New' }, { type: 'list', items: ['A (#1)'] }]);
  });
});

describe('inlineSpans', () => {
  it('reads code, bold and italic, and shows a link as its text', () => {
    expect(inlineSpans('Use `ds_x 1` for **this**, *not* [that](https://x.y).')).toEqual([
      { type: 'text', text: 'Use ' },
      { type: 'code', text: 'ds_x 1' },
      { type: 'text', text: ' for ' },
      { type: 'bold', text: 'this' },
      { type: 'text', text: ', ' },
      { type: 'italic', text: 'not' },
      { type: 'text', text: ' that.' },
    ]);
  });

  it('a lone asterisk stays text', () => {
    expect(inlineSpans('2 * 3')).toEqual([{ type: 'text', text: '2 * 3' }]);
  });
});

describe('releases', () => {
  const releases = [
    { tag: 'experimental-latest', name: 'DoD Studio 0.2.1-10 (experimental)', prerelease: true },
    { tag: 'v0.2.0', name: 'DoD Studio v0.2.0', prerelease: false },
  ];

  it('reads the version from the tag, or from the experimental build name', () => {
    expect(releases.map(releaseVersion)).toEqual(['0.2.1-10', '0.2.0']);
  });

  it('shows the experimental build only on the experimental channel', () => {
    expect(releasesForChannel(releases, 'stable').map((r) => r.tag)).toEqual(['v0.2.0']);
    expect(releasesForChannel(releases, 'experimental')).toHaveLength(2);
  });
});

describe('updatedSince', () => {
  it('only when an earlier start saw another version', () => {
    expect(updatedSince('0.2.0', '0.2.1')).toBe(true);
    expect(updatedSince('0.2.1', '0.2.1')).toBe(false);
    expect(updatedSince(null, '0.2.1')).toBe(false);
    expect(updatedSince('0.2.0', null)).toBe(false);
  });
});

describe('bundledNotesOrNull', () => {
  it("takes notes, not a dev server's index page or an empty file", () => {
    expect(bundledNotesOrNull('## New\n- A')).toBe('## New\n- A');
    expect(bundledNotesOrNull('<!doctype html><html>')).toBeNull();
    expect(bundledNotesOrNull('  ')).toBeNull();
  });
});

describe('notesOpenWithHeading', () => {
  // v0.2.1's stable body and the experimental build's, cut down (#1579).
  const STABLE = [
    'See assets below to download.',
    '',
    "## What's new",
    '',
    '### Capture',
    '- **Render while capturing** (off by default).',
  ].join('\n');
  const EXPERIMENTAL = [
    'On-demand experimental build from `dev`. Built from commit bc86633.',
    '',
    '## New since 0.2.1-17',
    '',
    '### New',
    '',
    '- Help > Report a problem saves your description. (#1574)',
    '',
    '<details><summary>Everything since v0.2.0</summary>',
    '',
    '### New',
    '',
    '- finished takes can be deleted automatically. (#716)',
    '',
    '</details>',
  ].join('\n');

  it("is true for a stable body (its own What's new heading)", () => {
    expect(notesOpenWithHeading(STABLE)).toBe(true);
  });
  it('is true for an experimental body (New since <build>)', () => {
    expect(notesOpenWithHeading(EXPERIMENTAL)).toBe(true);
  });
  it('is false for notes with no heading at all', () => {
    expect(notesOpenWithHeading('')).toBe(false);
  });
});
