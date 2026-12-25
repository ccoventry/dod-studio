import { describe, it, expect, vi } from 'vitest';

// Add its maps beside "Already split" (#1735): a demo still queued with its
// maps split next to it puts those files in its place.
vi.mock('./ipc_bridge.js', () => ({ demoSplitStatus: vi.fn(), demoRepairable: vi.fn(), logFrontendEvent: vi.fn() }));
vi.mock('./split_pane.js', () => ({ SHORT_MAP_SECONDS: 60 }));

// Just enough of an element for the hint: children, classes and clicks.
function fakeElement() {
  const el = {
    children: [], dataset: {}, hidden: false, disabled: false, title: '', textContent: '', className: '',
    listeners: {},
    append(...nodes) { el.children.push(...nodes); },
    addEventListener(type, fn) { el.listeners[type] = fn; },
    click() { el.listeners.click?.({ stopPropagation() {} }); },
    querySelector(sel) {
      const [cls, not] = sel.replace(/^\./, '').split(':not(.');
      return el.children.find((c) => c.className.split(' ').includes(cls) && !(not && c.className.split(' ').includes(not.replace(')', '')))) || null;
    },
  };
  return el;
}
globalThis.document = { createElement: () => fakeElement() };

const { multiMapHint, splitBlockedReason } = await import('./queue_multimap.js');
const { STRINGS } = await import('./strings.js');

const FILES = ['a_split1_armory.dem', 'a_split2_anzio.dem'];
const demo = { path: 'C:/demos/a.dem', signon_maps: ['dod_armory', 'dod_anzio'], streaks: [] };
const statusOf = (answer) => ({ last: () => answer, check: () => new Promise(() => {}) });
const byClass = (hint, cls) => hint.children.find((c) => c.className.split(' ').includes(cls));

describe('multiMapHint, Add its maps (#1735)', () => {
  it('shows Add its maps beside "Already split" and runs the handler with the pieces found', async () => {
    const onAddPieces = vi.fn(async () => true);
    const hint = multiMapHint(demo, vi.fn(), { status: statusOf({ split: true, files: FILES }), onAddPieces });
    const add = byClass(hint, 'multimap-add-pieces-btn');
    expect(byClass(hint, 'multimap-split-note').hidden).toBe(false);
    expect(add.hidden).toBe(false);
    expect(add.textContent).toBe(STRINGS.WORKSPACE.MULTI_MAP_ADD_PIECES);
    expect(add.title).toBe(STRINGS.WORKSPACE.multiMapAddPiecesTitle(FILES));
    add.click();
    await Promise.resolve();
    expect(onAddPieces).toHaveBeenCalledWith(demo, FILES);
  });

  it('still refuses the right-click Split Maps while "Already split" shows', () => {
    const hint = multiMapHint(demo, vi.fn(), { status: statusOf({ split: true, files: FILES }), onAddPieces: vi.fn() });
    expect(splitBlockedReason(hint)).toBe(byClass(hint, 'multimap-split-note').title);
  });

  it('offers no Add its maps before the maps are split, or with no handler', () => {
    const notSplit = multiMapHint(demo, vi.fn(), { status: statusOf({ split: false, files: [] }), onAddPieces: vi.fn() });
    expect(byClass(notSplit, 'multimap-add-pieces-btn').hidden).toBe(true);
    expect(byClass(notSplit, 'multimap-split-btn').hidden).toBe(false);
    const unwired = multiMapHint(demo, vi.fn(), { status: statusOf({ split: true, files: FILES }) });
    expect(byClass(unwired, 'multimap-add-pieces-btn')).toBeUndefined();
  });
});
