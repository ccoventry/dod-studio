import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { WORSE } from './better_copy.js';
import { createBetterCopyNotice } from './better_copy_notice.js';
import { STRINGS } from './strings.js';
import { demoOf } from './test_fixtures/recording_copies.js';

const S = STRINGS.BETTER_COPY;

class FakeNode {
  constructor() {
    Object.assign(this, { children: [], attributes: {}, listeners: {}, isConnected: true });
  }
  append(...nodes) { this.children.push(...nodes); }
  replaceChildren(...nodes) { this.children = nodes; }
  setAttribute(name, value) { this.attributes[name] = value; }
  getAttribute(name) { return this.attributes[name] ?? null; }
  addEventListener(type, listener) { this.listeners[type] = listener; }
  click() { this.listeners.click({ currentTarget: this }); }
  contains(node) { return node === this || this.children.some((child) => child.contains(node)); }
  all(className) {
    const within = this.children.flatMap((child) => child.all(className));
    return (this.className ?? '').includes(className) ? [this, ...within] : within;
  }
}

function setup(found) {
  const demo = demoOf('stick', [1], { damage: { read_up_to_secs: 700, bytes_unread: 9 } });
  const t = { demo, switching: false };
  t.copies = {
    betterOf: () => t.found, opened: vi.fn(), keepCopy: vi.fn(), isSwitching: () => t.switching,
    onOutsideChange: (listener) => { t.tell = listener; return () => {}; },
    switchCopy: vi.fn(() => { t.switching = true; return new Promise((resolve) => { t.end = resolve; }); }),
  };
  t.found = found;
  t.notice = createBetterCopyNotice(t.copies, { focusAfter: vi.fn(), onFilled: vi.fn() });
  t.buttons = () => ['highlights-better-switch', 'highlights-better-keep'].map((name) => t.notice.node.all(name)[0]);
  t.said = () => t.buttons().map((b) => [b.textContent, b.getAttribute('aria-disabled')]);
  t.notice.fill([demo]);
  return t;
}
const outside = (extra = {}) => ({
  outside: true, worse: WORSE.DAMAGED, repaired: false,
  better: { path: 'E:\\old\\whole.dem', lengthSecs: 2000, scan: null, driveGone: false, ...extra },
});

describe('the better copy notice while it switches (#1584)', () => {
  beforeEach(() => vi.stubGlobal('document', { createElement: () => new FakeNode(), activeElement: null, body: null }));
  afterEach(() => vi.unstubAllGlobals());

  it('says so on its own buttons and on those drawn again meanwhile, and presses once', () => {
    const t = setup(outside());
    expect(t.said()).toEqual([[S.SWITCH, 'false'], [S.KEEP, 'false']]);
    t.buttons()[0].click();
    const busy = [[S.SCANNING, 'true'], [S.KEEP, 'true']];
    expect(t.said()).toEqual(busy);
    // What it says changed, so its buttons are new ones.
    t.found = outside({ lengthSecs: 1800 });
    t.notice.fill([t.demo]);
    expect(t.said()).toEqual(busy);
    t.buttons().forEach((b) => b.click());
    expect(t.copies.switchCopy).toHaveBeenCalledTimes(1);
    expect(t.copies.keepCopy).not.toHaveBeenCalled();
    t.switching = false;
    t.tell();
    expect(t.said()).toEqual([[S.SWITCH, 'false'], [S.KEEP, 'false']]);
  });

  it('has Switch wait for a drive that is not there, and Keep say what it does', () => {
    const inProject = setup({ worse: WORSE.DAMAGED, repaired: false, better: demoOf('whole', [1, 2]) });
    expect(inProject.buttons()[1].title).toBe(S.KEEP_TITLE);
    inProject.buttons()[0].click();
    expect(inProject.said()).toEqual([[S.SWITCHING, 'true'], [S.KEEP, 'true']]);
    const t = setup(outside({ driveGone: true }));
    const [swap, keep] = t.buttons();
    expect([swap.title, swap.getAttribute('aria-disabled')]).toEqual([S.SWITCH_DRIVE_GONE, 'true']);
    expect([keep.title, keep.getAttribute('aria-disabled')]).toEqual([S.KEEP_TITLE_OUTSIDE, 'false']);
  });
});
