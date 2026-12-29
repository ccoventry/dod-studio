import { describe, it, expect, vi, afterEach } from 'vitest';
import { appendStopsShortMark, stopsShortMark } from './stops_short.js';

const SHORT = { frames: 70, of: 120 };
const finished = (path, extra = {}) => ({ outcome: 'finished', output_path: path, ...extra });
const row = (history, extra = {}) => ({ status: 'Finished', output_path: 'D:/a.mov', history, ...extra });

afterEach(() => vi.unstubAllGlobals());

describe('a video that ends before its take', () => {
  it('says where the video stops, and that the take is kept', () => {
    const mark = stopsShortMark(row([finished('D:/a.mov', { stops_short: SHORT })]));
    expect(mark.label).toBe('Stops early');
    expect(mark.title).toContain("The video stops at frame 70 of 120: the take can't be read further.");
    expect(mark.title).toContain('never removes the take by itself');
  });

  it("says a HUD video's HUD stands still from there", () => {
    const mark = stopsShortMark(row([finished('D:/a.mov', { stream: 'hud:hudcolor', stops_short: SHORT })]));
    expect(mark.title).toContain('The HUD in this video stops at frame 70 of 120 and stands still from there');
    expect(mark.title).toContain('never removes the take by itself');
  });

  it('marks only the video the row shows', () => {
    const cut = finished('D:/a.mov', { stops_short: SHORT });
    expect(stopsShortMark(row([finished('D:/a.mov')]))).toBeNull();
    expect(stopsShortMark(row([cut, finished('D:/a_1.mov')], { output_path: 'D:/a_1.mov' }))).toBeNull();
    // Rendered again under the same name once the short one was deleted.
    expect(stopsShortMark(row([cut, finished('D:/a.mov')]))).toBeNull();
    expect(stopsShortMark(row([cut], { status: 'Queued' }))).toBeNull();
    expect(stopsShortMark(row(undefined))).toBeNull();
    expect(stopsShortMark(null)).toBeNull();
  });

  it("puts the mark beside the take's name", () => {
    vi.stubGlobal('document', { createElement: () => ({}) });
    const cell = { items: [], append(...items) { this.items.push(...items); } };
    appendStopsShortMark(cell, row([finished('D:/a.mov')]));
    expect(cell.items).toEqual([]);
    appendStopsShortMark(cell, row([finished('D:/a.mov', { stops_short: SHORT })]));
    expect(cell.items[1]).toMatchObject({ className: 'rj-stops-short', textContent: 'Stops early' });
    expect(() => appendStopsShortMark(null, row([]))).not.toThrow();
  });
});
