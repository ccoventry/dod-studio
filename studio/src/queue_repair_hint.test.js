import { describe, it, expect, vi } from 'vitest';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn(), demoRepairable: vi.fn(), demoSplitStatus: vi.fn() }));

// Just enough of an element for the hint's buttons.
function fakeElement() {
  return {
    children: [], dataset: {}, hidden: false, title: '', textContent: '', className: '',
    append(...nodes) { this.children.push(...nodes); },
    addEventListener() {},
    querySelectorAll() { return []; },
  };
}
globalThis.document = { createElement: () => fakeElement() };

const { damagedRepairHint } = await import('./queue_repair_hint.js');
const { STRINGS } = await import('./strings.js');

const R = STRINGS.REPAIR;
const pending = () => new Promise(() => {});
const status = { last: () => null, check: pending };
// The repair check's answer already in: repairable, cut off or not.
const repairable = (cutOff) => ({ last: () => true, lastMaps: () => null, lastCutOff: () => cutOff, checkMaps: pending });

function hint(path, cutOff) {
  const offers = [];
  const demo = { path, damage: { read_up_to_secs: 410.2 }, signon_maps: ['dod_anzio'] };
  const el = damagedRepairHint(demo, { repair: vi.fn() }, { status, repairable: repairable(cutOff), onOffer: (o) => offers.push(o) });
  return { el, offers };
}

describe('damagedRepairHint', () => {
  it("titles a cut-off demo's Repair as one that plays up to the cut, which playdemo refuses, and tells the text around it (#1983)", () => {
    const { el, offers } = hint('C:/demos/cut.dem', true);
    expect(el.hidden).toBe(false);
    expect(el.children[0].title).toBe(R.queueButtonTitleCutOff('6:50'));
    expect(offers).toEqual(['cut_off']);
  });

  it('keeps the gap wording for a demo with a gap', () => {
    const { el, offers } = hint('C:/demos/gap.dem', false);
    expect(el.children[0].title).toBe(R.queueButtonTitle('6:50'));
    expect(offers).toEqual(['offered']);
  });
});
