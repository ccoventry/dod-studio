import { describe, expect, it, vi } from 'vitest';
import { highlightMenuItems } from './highlight_menu_items.js';
import { STRINGS } from './strings.js';

const S = STRINGS.HIGHLIGHTS_SIDE;

function items(facts = {}, run = {}) {
  return highlightMenuItems({ demo: {}, streak: {}, clip: null, offer: null, tickTitle: 'why', time: '6:50', ...facts }, run).filter(Boolean);
}
const labels = (list) => list.map((item) => (item.separator ? '-' : item.label));
const find = (list, label) => list.find((item) => item.label === label);

describe('highlightMenuItems', () => {
  it('opens first, then changes, then copies', () => {
    expect(labels(items({ offer: 'tick' }))).toEqual([
      'Open in Clips', 'Open in Demo Analyzer', 'Open Folder in Explorer', '-', 'Tick for capture', 'Add a note', '-', 'Copy Time (6:50)',
    ]);
  });

  it('dims Open in Clips with the reason while the highlight has no clip', () => {
    expect(find(items(), S.OPEN_IN_CLIPS).disabled).toBe(S.NOT_IN_CLIPS);
    expect(find(items({ streak: { curation: 'Skip' } }), S.OPEN_IN_CLIPS).disabled).toBe(STRINGS.HIGHLIGHTS.SKIPPED_CB_TITLE);
    expect(find(items({ clip: {} }), S.OPEN_IN_CLIPS).disabled).toBe(false);
  });

  it('dims what needs the demo\'s file while the demo is missing, and only that', () => {
    const dimmed = items({ demo: { missing: true }, clip: {} }).filter((item) => item.disabled);
    expect(labels(dimmed)).toEqual(['Open in Demo Analyzer', 'Open Folder in Explorer']);
    expect(dimmed[0].disabled).toBe(STRINGS.CONTEXT_MENU.DEMO_MISSING);
  });

  it('ticks, unticks, or has neither, as an open line does', () => {
    const setTick = vi.fn();
    find(items({ offer: 'tick' }, { setTick }), S.TICK_FOR_CAPTURE).onSelect();
    find(items({ offer: 'untick' }, { setTick }), S.UNTICK_FOR_CAPTURE).onSelect();
    expect(setTick.mock.calls).toEqual([[true], [false]]);
    expect(labels(items()).filter((label) => /tick/i.test(label))).toEqual([]);
  });

  it('says whether there is a note to edit', () => {
    expect(labels(items({ streak: { notes: 'Through the doorway' } }))).toContain('Edit the note');
    expect(labels(items({ streak: { notes: '  ' } }))).toContain('Add a note');
  });
});
