// Needs attention's Remove all and garbage cans redraw the window, which
// replaces the button a confirm gives the focus back to: the focus stays in
// the window instead of on nothing (#2418). The rest of the window is covered
// by tests/e2e/queue-attention.spec.js.
import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
vi.mock('./master_pane.js', () => ({
  getRowActionHandlers: () => ({}),
  removeQueuedDemo: vi.fn(),
  removeQueuedDemoAsking: vi.fn(),
  setQueueAttentionView: vi.fn(),
}));
vi.mock('./queue_multimap.js', () => ({ JOB: {}, multiMapHint: vi.fn(), isMultiMapDemo: () => false, isSplitting: () => false, startSplit: vi.fn() }));
vi.mock('./queue_repair_hint.js', () => ({ damagedRepairHint: vi.fn(), isRepairing: () => false, startRepair: vi.fn() }));
vi.mock('./repair_view.js', () => ({ isDamagedDemo: () => false }));
vi.mock('./repair_status.js', () => ({ mapsToSplit: vi.fn(async () => []), offersRepair: () => false, repairableStatus: {} }));
vi.mock('./split_status.js', () => ({ isAlreadySplit: () => false, splitStatus: { last: () => null, check: vi.fn() } }));
vi.mock('./themed_confirm.js', () => ({ isDialogOpenBesides: vi.fn(() => false), themedConfirm: vi.fn() }));
vi.mock('./take_index.js', () => ({ isDemoTracked: () => true }));
vi.mock('./queue_demo_jobs.js', async (orig) => ({ ...(await orig()), refuseBusyDemos: (demos) => demos }));
vi.mock('./toast.js', () => ({ showToast: vi.fn() }));
vi.mock('./map_warnings.js', () => ({ onMapProblemsChange: vi.fn(), visibleMapProblems: () => [] }));
vi.mock('./list_editor.js', () => ({ TRASH_ICON_SVG: '<svg></svg>' }));

/** Just enough of an element: a tree whose replaced children leave it, class
 *  lookups, focus and clicks. */
class El {
  constructor(tag) {
    this.tagName = tag;
    this.children = [];
    this.parentNode = null;
    this.style = {};
    this.dataset = {};
    this.className = '';
    this.disabled = false;
    this.listeners = {};
  }
  append(...nodes) {
    for (const given of nodes) {
      const node = typeof given === 'string' ? Object.assign(new El('#text'), { textContent: given }) : given;
      node.parentNode = this;
      this.children.push(node);
    }
  }
  replaceChildren(...nodes) {
    for (const child of this.children) child.parentNode = null;
    this.children = [];
    this.append(...nodes);
  }
  setAttribute(name, value) { this[name] = value; }
  addEventListener(type, fn) { (this.listeners[type] ||= []).push(fn); }
  click() { (this.listeners.click || []).forEach((fn) => fn({ target: this })); }
  focus() { document.activeElement = this; }
  get isConnected() { return modal.contains(this); }
  getClientRects() { return [{}]; }
  contains(other) {
    for (let at = other; at; at = at.parentNode) if (at === this) return true;
    return false;
  }
  *descendants() {
    for (const child of this.children) {
      yield child;
      yield* child.descendants();
    }
  }
  matches(sel) {
    return this.tagName === sel || this.className.split(' ').includes(sel.replace(/^\./, ''));
  }
  closest(sel) {
    for (let at = this; at; at = at.parentNode) if (at.matches(sel)) return at;
    return null;
  }
  querySelectorAll(sel) { return [...this.descendants()].filter((el) => el.matches(sel)); }
  querySelector(sel) { return this.querySelectorAll(sel)[0] ?? null; }
  createTHead() {
    const head = new El('thead');
    head.insertRow = () => {
      const row = new El('tr');
      head.append(row);
      return row;
    };
    this.append(head);
    return head;
  }
  createTBody() {
    const body = new El('tbody');
    this.append(body);
    return body;
  }
}

const byId = {};
for (const id of ['queue-attention-modal', 'queue-attention-rows', 'queue-attention-close-btn', 'queue-attention-review-btn', 'queue-attention-bar', 'queue-attention-text', 'queue-attention-clear']) {
  byId[`#${id}`] = new El(id === 'queue-attention-rows' || id === 'queue-attention-modal' ? 'div' : 'button');
}
const modal = byId['#queue-attention-modal'];
modal.style.display = 'none';
const box = new El('div');
box.className = 'modal-content';
box.append(byId['#queue-attention-rows'], byId['#queue-attention-close-btn']);
modal.append(box);
const body = new El('body');
const pageKeys = [];
let windows = []; // the app's `.modal` windows
globalThis.document = {
  activeElement: null,
  body,
  createElement: (tag) => new El(tag),
  querySelector: (sel) => byId[sel] ?? null,
  addEventListener: (type, fn) => pageKeys.push(fn),
  querySelectorAll: () => windows,
};

const { createQueueAttention } = await import('./queue_attention.js');
const { removeQueuedDemo, removeQueuedDemoAsking } = await import('./master_pane.js');
const { themedConfirm } = await import('./themed_confirm.js');

let demos;
const camera = (name) => ({ name, path: `C:/demos/${name}`, streaks: [{ notes: 'keep' }], no_camera_data: true });
const view = createQueueAttention({ getDemos: () => demos, groups: { offers: () => [], answer: vi.fn() } });

const section = () => byId['#queue-attention-rows'].children.find((s) => s.dataset.kind === 'camera');
const removeAll = () => section()?.querySelector('queue-attention-all');
const garbageCan = () => section()?.querySelector('list-editor-remove-btn');

/** Opens the window, as Review & fix does. */
function openWindow() {
  byId['#queue-attention-review-btn'].click();
  expect(modal.style.display).toBe('flex');
}

/** A confirm answered `answer`, after which focus is wherever the dialog
 *  returned it: the button that opened it, if that is still on the page. */
function confirmAnswering(answer) {
  themedConfirm.mockImplementationOnce(() => {
    const opener = document.activeElement;
    document.activeElement = body;
    return Promise.resolve(answer).then((yes) => {
      if (opener?.parentNode && modal.contains(opener)) opener.focus();
      return yes;
    });
  });
}

beforeEach(() => {
  vi.clearAllMocks();
  demos = [camera('a.dem'), camera('b.dem')];
  modal.style.display = 'none';
  view.reset();
  document.activeElement = body;
  removeQueuedDemo.mockImplementation((demo) => {
    demos = demos.filter((d) => d.path !== demo.path);
    return true;
  });
});

describe('the focus after a row of Needs attention is dismissed (#2273)', () => {
  const dismissOf = (at) => section().querySelectorAll('.queue-attention-dismiss')[at];

  it('goes to the × of the row that took its place, then to Close', () => {
    openWindow();
    dismissOf(0).focus();
    dismissOf(0).click();
    expect(section().querySelectorAll('.queue-attention-row')).toHaveLength(1);
    expect(document.activeElement).toBe(dismissOf(0));
    dismissOf(0).click();
    expect(section()).toBeUndefined();
    expect(document.activeElement).toBe(byId['#queue-attention-close-btn']);
  });

  it('stays where it was when a redraw comes from elsewhere', () => {
    openWindow();
    garbageCan().focus();
    const before = garbageCan();
    view.draw(demos);
    expect(garbageCan()).not.toBe(before);
    expect(document.activeElement).toBe(garbageCan());
  });

  it("goes to the window's box, not to another row, when its own row goes by itself", () => {
    openWindow();
    dismissOf(0).focus();
    demos = demos.slice(1);
    view.draw(demos);
    expect(section().querySelectorAll('.queue-attention-row')).toHaveLength(1);
    expect(document.activeElement).toBe(box);
    demos = [];
    dismissOf(0).focus();
    view.draw(demos);
    expect(document.activeElement).toBe(box);
  });

  it("goes to the window's box when a section goes by itself, not to Close", () => {
    openWindow();
    section().querySelector('.queue-attention-dismiss-all').focus();
    demos = [];
    view.draw(demos);
    expect(document.activeElement).toBe(box);
  });

  it('forgets a dismissed row once it is drawn: one that came back leaves by itself', () => {
    openWindow();
    const [first, second] = demos;
    dismissOf(0).focus();
    dismissOf(0).click();
    demos = [second];
    view.draw(demos);
    demos = [first, second];
    view.draw(demos);
    dismissOf(0).focus();
    demos = [second];
    view.draw(demos);
    expect(document.activeElement).toBe(box);
  });

  it("goes to the window's box while its button is disabled", async () => {
    openWindow();
    let during = null;
    themedConfirm.mockImplementationOnce(async () => {
      during = document.activeElement;
      return false;
    });
    removeAll().focus();
    removeAll().click();
    expect(during).toBe(box);
    expect(removeAll().disabled).toBe(true);
    await vi.waitFor(() => expect(document.activeElement).toBe(removeAll()));
  });

  it("keeps a table where it was scrolled to", () => {
    openWindow();
    section().querySelector('.queue-attention-table-wrap').scrollTop = 120;
    view.draw(demos);
    expect(section().querySelector('.queue-attention-table-wrap').scrollTop).toBe(120);
  });

  it('goes to Close when Dismiss all took the section', () => {
    openWindow();
    const all = section().querySelector('.queue-attention-dismiss-all');
    all.focus();
    all.click();
    expect(document.activeElement).toBe(byId['#queue-attention-close-btn']);
  });
});

describe('the focus after Needs attention removes demos (#2418)', () => {
  it('goes back to Remove all when its confirm is cancelled, though the redraw made a new button', async () => {
    openWindow();
    const opener = removeAll();
    opener.focus();
    confirmAnswering(false);
    opener.click();
    // Disabled and redrawn while its confirm is open: the old button is gone.
    expect(removeAll()).not.toBe(opener);
    expect(removeAll().disabled).toBe(true);
    await vi.waitFor(() => expect(removeAll().disabled).toBe(false));
    expect(document.activeElement).toBe(removeAll());
    expect(demos).toHaveLength(2);
  });

  it('goes to Close when Remove all took every demo and its section', async () => {
    openWindow();
    removeAll().focus();
    confirmAnswering(true);
    removeAll().click();
    await vi.waitFor(() => expect(demos).toHaveLength(0));
    expect(section()).toBeUndefined();
    expect(document.activeElement).toBe(byId['#queue-attention-close-btn']);
  });

  it("goes to the section's Remove all when a garbage can's demo is removed", async () => {
    openWindow();
    removeQueuedDemoAsking.mockImplementationOnce(async (demo) => {
      demos = demos.filter((d) => d.path !== demo.path);
      return true;
    });
    garbageCan().focus();
    garbageCan().click();
    await vi.waitFor(() => expect(demos).toHaveLength(1));
    expect(document.activeElement).toBe(removeAll());
  });

  it('stays on the garbage can when its question is cancelled', async () => {
    openWindow();
    const can = garbageCan();
    removeQueuedDemoAsking.mockResolvedValueOnce(false);
    can.focus();
    can.click();
    await Promise.resolve();
    await Promise.resolve();
    expect(document.activeElement).toBe(can);
  });
});

describe('the Needs attention window (part of #2273)', () => {
  const another = (place) => ({ isConnected: true, getClientRects: () => [{}], compareDocumentPosition: () => place });
  const esc = () => pageKeys.forEach((fn) => fn({ key: 'Escape', stopImmediatePropagation: () => {} }));

  it('closes on Esc with another window open beneath it, and not with one over it', () => {
    vi.stubGlobal('getComputedStyle', () => ({ zIndex: '1000' }));
    modal.compareDocumentPosition = () => 4; // the other one follows it in the page
    openWindow();
    windows = [modal, another(2)];
    esc();
    expect(modal.style.display).toBe('flex');
    modal.compareDocumentPosition = () => 2;
    windows = [modal, another(4)];
    esc();
    expect(modal.style.display).toBe('none');
    windows = [];
    vi.unstubAllGlobals();
  });

  it('gives a long file name places to wrap at its underscores', () => {
    demos = [camera('dod_anzio_half1.dem')];
    openWindow();
    const name = section().querySelector('.queue-attention-demo');
    expect(name.children.map((c) => (c.tagName === 'wbr' ? '|' : c.textContent)).join('')).toBe('dod_|anzio_|half1.dem');
    expect(name.title).toBe('dod_anzio_half1.dem');
  });
});
