import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

// Which draws of Highlight Details keep the focus, or wait for a box being typed in
// (redraw_focus.js, whose own test covers how).
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('./nav.js', () => ({ switchNavTab: vi.fn() }));
vi.mock('./analyzer_pane.js', () => ({ openAnalyzerDemo: vi.fn() }));
const kept = vi.hoisted(() => ({ redrawKeepingFocus: vi.fn((_container, _cards, redraw) => redraw()), waitsForTyping: vi.fn() }));
vi.mock('./redraw_focus.js', () => kept);

const demo = (name) => ({ name, path: `C:/demos/${name}`, streaks: [] });

let pane;
beforeEach(async () => {
  vi.resetModules();
  vi.stubGlobal('window', { addEventListener: () => {} });
  vi.stubGlobal('document', { querySelector: () => null, querySelectorAll: () => [], activeElement: null, body: {} });
  kept.redrawKeepingFocus.mockClear();
  kept.waitsForTyping.mockReset().mockReturnValue(false);
  pane = await import('./detail_pane.js');
});
afterEach(() => vi.unstubAllGlobals());

describe('a draw of Highlight Details asked for by the app (#2273)', () => {
  it('keeps the keyboard in its place when a take or a render lands on the open demo', () => {
    const open = demo('a.dem');
    pane.renderDetailView(open, 0);
    expect(kept.redrawKeepingFocus).not.toHaveBeenCalled();
    pane.renderDetailView(open, 0);
    expect(kept.redrawKeepingFocus).toHaveBeenCalledTimes(1);
    expect(pane.shownDemos()).toEqual([open]);
  });

  it('waits while a box is typed in, but not to show another demo', () => {
    const [open, other] = [demo('a.dem'), demo('b.dem')];
    pane.renderDetailView(open, 0);
    kept.waitsForTyping.mockReturnValue(true);
    pane.renderDetailView(open, 0);
    expect(kept.redrawKeepingFocus).not.toHaveBeenCalled();
    const [, cards, redraw] = kept.waitsForTyping.mock.calls[0];
    expect(cards).toBe('.highlight-card');
    redraw();
    expect(kept.redrawKeepingFocus).toHaveBeenCalledTimes(1);
    pane.renderDetailView(other, 1);
    expect(pane.shownDemos()).toEqual([other]);
  });

  it('leaves the focus alone for another demo, and when the cards listed are of other demos', () => {
    const [open, other, third] = [demo('a.dem'), demo('b.dem'), demo('c.dem')];
    let parts = [open];
    pane.setDetailGroupParts(() => ({ parts, numbers: [1, 2], count: 2 }));
    pane.renderDetailView(open, 0);
    for (const now of [[other, open], [third, open]]) {
      parts = now;
      pane.renderDetailView(open, 0);
      expect(pane.shownDemos()).toEqual(now);
    }
    pane.renderDetailView(other, 1);
    expect(kept.waitsForTyping).not.toHaveBeenCalled();
    expect(kept.redrawKeepingFocus).not.toHaveBeenCalled();
  });
});
