import { describe, it, expect, vi, beforeEach } from 'vitest';

// The Review & fix window's Split all and Repair all (#2065) hold the project
// open for the whole run (#2262): between one demo's job and the next, while
// the next demo is checked, no job runs, yet the run goes on with this
// project's list. The rows themselves are covered by
// queue_attention_logic.test.js, the focus after a remove by
// queue_attention.test.js, whose stand-in page is its own.
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./master_pane.js', () => ({
  getRowActionHandlers: () => ({ split: vi.fn(), repair: { repair: vi.fn() } }),
  removeQueuedDemo: vi.fn(),
  removeQueuedDemoAsking: vi.fn(),
  setQueueAttentionView: vi.fn(),
}));
vi.mock('./queue_multimap.js', () => ({
  JOB: { DONE: 'done', FAILED: 'failed', CANCELLED: 'cancelled', BUSY: 'busy' },
  multiMapHint: () => el('span'),
  isMultiMapDemo: () => false,
  isSplitting: () => false,
  startSplit: vi.fn(async () => 'done'),
}));
vi.mock('./queue_repair_hint.js', () => ({ damagedRepairHint: () => el('span'), isRepairing: () => false, startRepair: vi.fn() }));
vi.mock('./repair_view.js', () => ({ isDamagedDemo: () => false }));
vi.mock('./repair_status.js', () => ({ mapsToSplit: vi.fn(async () => []), offersRepair: () => true, repairableStatus: {} }));
vi.mock('./split_status.js', () => ({ isAlreadySplit: () => false, splitStatus: {} }));
vi.mock('./themed_confirm.js', () => ({ isDialogOpenBesides: () => false, themedConfirm: vi.fn() }));
vi.mock('./take_index.js', () => ({ isDemoTracked: () => false }));
vi.mock('./map_warnings.js', () => ({ onMapProblemsChange: () => {}, visibleMapProblems: () => [] }));
vi.mock('./list_editor.js', () => ({ TRASH_ICON_SVG: '' }));
vi.mock('./queue_attention_logic.js', async (importOriginal) => {
  const real = await importOriginal();
  return {
    ...real,
    // Every demo given is a two-map demo to split.
    attentionItems: ({ demos }) => demos.map((d) => ({ id: `split:${d.path}`, kind: real.KIND.SPLIT, demos: [d] })),
    barCounts: (items) => ({ total: items.length, demos: items.length, counts: {} }),
  };
});

/** A stand-in element: what the window builds and clicks. */
function el(tag) {
  const e = {
    tag, children: [], style: {}, dataset: {}, className: '', listeners: {}, hidden: false, disabled: false,
    append(...c) { e.children.push(...c); },
    replaceChildren(...c) { e.children = c; },
    addEventListener(type, fn) { e.listeners[type] = fn; },
    setAttribute() {},
    focus() {},
    querySelector: () => null,
    createTHead() {
      const head = el('thead');
      e.children.push(head);
      return { insertRow: () => { const row = el('tr'); head.children.push(row); return row; } };
    },
    createTBody() {
      const body = el('tbody');
      e.children.push(body);
      return body;
    },
  };
  return e;
}

const els = {
  '#queue-attention-modal': el('div'),
  '#queue-attention-rows': el('div'),
};
globalThis.document = {
  querySelector: (selector) => els[selector] ?? null,
  createElement: el,
  addEventListener() {},
};

const { createQueueAttention } = await import('./queue_attention.js');
const { startSplit } = await import('./queue_multimap.js');
const { refuseDuringDemoJobs } = await import('./queue_demo_jobs.js');
const { showToast } = await import('./toast.js');

/** Every element below `e` with the class `name`. */
function find(e, name) {
  return [...(e.className === name ? [e] : []), ...(e.children ?? []).flatMap((c) => find(c, name))];
}

beforeEach(() => vi.clearAllMocks());

describe('Split all', () => {
  it('holds the project while the next demo is checked between two splits, and lets it go once the run ends', async () => {
    const demos = [{ path: 'C:/demos/a.dem', signon_maps: ['dod_anzio', 'dod_avalanche'] },
      { path: 'C:/demos/b.dem', signon_maps: ['dod_flash', 'dod_kalt'] }];
    let releaseCheck;
    const secondCheck = new Promise((resolve) => { releaseCheck = resolve; });
    const split = {
      check: vi.fn((path) => (path === 'C:/demos/b.dem' ? secondCheck : Promise.resolve())),
      last: () => null,
    };
    const view = createQueueAttention({ getDemos: () => demos, groups: { offers: () => [] }, split, repairable: {} });
    els['#queue-attention-modal'].style.display = 'flex';
    view.draw(demos);
    const [splitAll] = find(els['#queue-attention-rows'], 'queue-attention-all');
    const run = splitAll.listeners.click();
    // The first demo split, the second one's check still out: no job runs.
    await vi.waitFor(() => expect(split.check).toHaveBeenCalledWith('C:/demos/b.dem', demos[1].signon_maps));
    expect(startSplit).toHaveBeenCalledOnce();
    expect(refuseDuringDemoJobs()).toBe(true);
    expect(showToast).toHaveBeenCalledWith('Split all is running: this project stays open until it ends.', 'warning', 8000);
    releaseCheck();
    await run;
    expect(startSplit).toHaveBeenCalledTimes(2);
    expect(refuseDuringDemoJobs()).toBe(false);
  });
});
