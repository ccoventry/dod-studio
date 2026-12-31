import { describe, it, expect } from 'vitest';
import { betterCopyText, lengthSecs, recorderText, tickText, totalsText, workTitle } from './demos_page_logic.js';
import { queueTotals } from './queue_totals.js';

const demo = (streaks) => ({ path: 'a.dem', streaks });

describe('lengthSecs', () => {
  it('is the frames over the frames a second, a folded recording\'s parts added up', () => {
    const half = { playback_frames: 60_000, tickrate: 100 };
    expect(lengthSecs([half])).toBe(600);
    expect(lengthSecs([half, { playback_frames: 9000, tickrate: 50 }])).toBe(780);
  });

  it('says nothing rather than a length that leaves one part out', () => {
    const lost = { playback_frames: 0, tickrate: 100 };
    expect(lengthSecs([lost])).toBe(null);
    expect(lengthSecs([{ playback_frames: 60_000, tickrate: 100 }, lost])).toBe(null);
    expect(lengthSecs([{}])).toBe(null);
    expect(lengthSecs([])).toBe(null);
  });
});

describe('recorderText', () => {
  it('is the player\'s name, or their id where a scan found no name', () => {
    expect(recorderText({ is_pov: true }, { id: '1', name: ' m00cat ' })).toBe('m00cat');
    expect(recorderText({ is_pov: true }, { id: '1', name: '' })).toBe('1');
  });

  it('says an HLTV demo is one, and that nobody was found for another', () => {
    expect(recorderText({ is_pov: false }, null)).toBe('HLTV demo');
    expect(recorderText({ is_pov: true }, null)).toBe('No recording player found');
    expect(recorderText({}, null)).toBe('No recording player found');
  });
});

describe('tickText', () => {
  it('counts every tick, and says how many a search or filter hides', () => {
    expect(tickText({ ticked: ['a'], shown: ['a', 'b'], total: 2 })).toBe('1 of 2 ticked');
    expect(tickText({ ticked: ['a', 'b', 'c'], shown: ['a'], total: 5 })).toBe('3 of 5 ticked, 2 hidden');
  });
});

describe('the demos shown, and a card\'s tooltip', () => {
  const totals = queueTotals([demo([{ status: 'Pending', selected: true }, {}])]);

  it('adds up the demos shown, and says so when some are not', () => {
    expect(totalsText({ totals, total: 1 })).toBe('1 demo · 2 highlights');
    expect(totalsText({ totals, total: 4 })).toBe('1 of 4 demos · 2 highlights');
  });

  it('says where a demo\'s clips are and why Clear keeps it, and nothing for a demo with no work', () => {
    expect(workTitle({ totals, reasons: ['a note'] }).split('\n')).toEqual([
      'On the Clips page: 1 Pending.', '1 ticked for capture.', 'This demo has a note. "Clear demos with no work" keeps it.',
    ]);
    expect(workTitle({ totals: queueTotals([demo([{}])]), reasons: [] })).toBe('');
  });
});

describe('betterCopyText', () => {
  const said = (found) => betterCopyText({ better: { path: 'E:\\old\\whole.dem' }, ...found });
  const outside = (extra) => said({ outside: true, better: { path: 'E:\\old\\whole.dem', scan: null, driveGone: false, ...extra } });

  it('says where the better copy is, and calls none better that nobody scanned', () => {
    const title = 'whole.dem is a better copy of this demo. Open this one to switch to it.';
    expect(said({})).toEqual({ text: 'Better copy in the project', title });
    expect(outside({ scan: {} })).toEqual({ text: 'Better copy on this PC', title });
    expect(outside({})).toEqual({ text: 'Another copy on this PC', title: title.replace('is a', 'may be a') });
    expect(outside({ scan: {}, driveGone: true }).text).toBe("Another copy, on a drive that isn't connected");
  });
});
