import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';

const logFrontendEvent = vi.hoisted(() => vi.fn());
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent }));

const { applyHighlightTagSettings, HIGHLIGHT_TAG_IDS, highlightTagSettings, isTagShown, startHighlightTagPicker } = await import('./highlight_tag_picker.js');
const { highlightTags, highlightTagsHtml } = await import('./highlight_tags.js');
const { STRINGS } = await import('./strings.js');

const S = STRINGS.HIGHLIGHT_TAGS;

/** Enough of an element for the picker. */
function fakeNode(tag = 'div') {
  const listeners = {};
  return {
    tag, children: [], dataset: {}, hidden: false,
    append(...nodes) { this.children.push(...nodes); },
    addEventListener: (type, fn) => { listeners[type] = fn; },
    change(checked) { this.checked = checked; listeners.change(); },
  };
}

/** The page: the empty group for the boxes, and the tag rows already drawn. */
function page(rows = []) {
  const boxes = fakeNode();
  const drawn = rows.map((ids) => {
    const row = fakeNode('ul');
    row.append(...ids.map((id) => Object.assign(fakeNode('li'), { dataset: { tag: id } })));
    return row;
  });
  const inputs = () => boxes.children.map((line) => line.children[0]);
  vi.stubGlobal('document', {
    createElement: fakeNode,
    querySelector: (sel) => (sel === '#config-highlight-tags' ? boxes : null),
    querySelectorAll: (sel) => (sel === '.highlight-tags' ? drawn : inputs()),
  });
  return { inputs, box: (id) => inputs().find((b) => b.value === id), drawn };
}

const shown = (rows) => rows.map((row) => (row.hidden ? null : row.children.filter((c) => !c.hidden).map((c) => c.dataset.tag)));

describe('the boxes for the highlight tags (#1132)', () => {
  beforeEach(() => { page(); applyHighlightTagSettings({}); logFrontendEvent.mockClear(); });
  afterEach(() => vi.unstubAllGlobals());

  it('has a ticked box with words for every tag, and no words left over', () => {
    const { inputs } = page();
    startHighlightTagPicker({ persist: vi.fn() });
    expect(inputs().map((b) => b.value)).toEqual(HIGHLIGHT_TAG_IDS);
    expect(inputs().every((b) => b.checked)).toBe(true);
    expect(Object.keys(S.PICKER).sort()).toEqual([...HIGHLIGHT_TAG_IDS].sort());
  });

  it('knows every tag a highlight can get', () => {
    // Each `id: '...'` in highlight_tags.js, and the flag tags, whose ids are the scan's.
    const source = (name) => readFileSync(new URL(name, import.meta.url), 'utf8');
    const own = [...source('./highlight_tags.js').matchAll(/\bid: '([a-z_]+)'/g)].map((m) => m[1]);
    const kinds = [...source('./highlight_tags.js').matchAll(/multiKillTags\(.*?, '([a-z_]+)'/g)].map((m) => m[1]);
    const ids = new Set([...own, ...kinds, ...Object.keys(S.FLAG_LABELS)]);
    expect([...ids].sort()).toEqual([...HIGHLIGHT_TAG_IDS].sort());
  });

  it('takes an unticked tag off the cards at once, saves it, and brings it back', () => {
    const persist = vi.fn();
    const { box, drawn } = page([['melee', 'pistol'], ['melee']]);
    startHighlightTagPicker({ persist });
    box('melee').change(false);
    expect(shown(drawn)).toEqual([['pistol'], null]);
    expect(highlightTagSettings()).toEqual({ hidden_highlight_tags: ['melee'] });
    expect(logFrontendEvent).toHaveBeenLastCalledWith('Highlight tags: Melee is off the cards.');
    box('melee').change(true);
    expect(shown(drawn)).toEqual([['melee', 'pistol'], ['melee']]);
    expect(highlightTagSettings()).toEqual({ hidden_highlight_tags: [] });
    expect(persist).toHaveBeenCalledTimes(2);
  });

  it('shows what the settings file says, and keeps a tag only a newer build knows', () => {
    const { box, drawn } = page([['pistol']]);
    startHighlightTagPicker({ persist: vi.fn() });
    applyHighlightTagSettings({ hidden_highlight_tags: ['pistol', 'from_a_newer_build'] });
    expect([box('pistol').checked, box('melee').checked]).toEqual([false, true]);
    expect(shown(drawn)).toEqual([null]);
    box('melee').change(false);
    expect(highlightTagSettings()).toEqual({ hidden_highlight_tags: ['pistol', 'from_a_newer_build', 'melee'] });
  });

  it('leaves every tag on for a settings file without the field, or with something else in it', () => {
    for (const settings of [undefined, {}, { hidden_highlight_tags: null }, { hidden_highlight_tags: 'melee' }, { hidden_highlight_tags: [3] }]) {
      applyHighlightTagSettings(settings);
      expect(HIGHLIGHT_TAG_IDS.every(isTagShown)).toBe(true);
      expect(highlightTagSettings()).toEqual({ hidden_highlight_tags: [] });
    }
  });

  it('draws a card with the tag hidden, and the highlight still has it', () => {
    const streak = { kills: [[1, 1, 'Luger'], [900, 9, 'Spade']], start_index: 0, end_index: 1 };
    const html = () => highlightTagsHtml(streak);
    const all = highlightTags(streak).map((t) => t.id);
    expect(all).toEqual(['melee', 'pistol']);
    expect(html()).not.toContain('hidden');
    applyHighlightTagSettings({ hidden_highlight_tags: ['melee'] });
    expect(html()).toMatch(/data-tag="melee"[^>]* hidden>/);
    expect(html()).not.toMatch(/(data-tag="pistol"|class="highlight-tags")[^>]* hidden>/);
    expect(highlightTags(streak).map((t) => t.id)).toEqual(all);
    applyHighlightTagSettings({ hidden_highlight_tags: all });
    expect(html()).toMatch(/class="highlight-tags"[^>]* hidden>/);
  });
});
