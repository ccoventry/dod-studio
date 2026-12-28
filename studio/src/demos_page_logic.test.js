import { describe, it, expect } from 'vitest';
import { cardWords, footText, lengthSecs, recorderText, tickText } from './demos_page_logic.js';
import { queueTotals } from './queue_totals.js';
import { CURATION } from './take_index.js';

const demo = (streaks) => ({ path: 'a.dem', streaks });
const words = (streaks, clips = 0, reasons = []) =>
  cardWords({ totals: queueTotals([demo(streaks)]), clips, reasons });
const texts = (list) => list.map((w) => w.text);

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

describe('cardWords', () => {
  it('counts the highlights and the ones with no mark yet', () => {
    expect(texts(words([{}, {}, { curation: CURATION.SKIP }]))).toEqual(['3 highlights', '2 to review']);
    expect(texts(words([{ curation: CURATION.KEEP }]))).toEqual(['1 highlight', 'all reviewed']);
    expect(texts(words([]))).toEqual(['0 highlights']);
  });

  it('claims no review of highlights that are all another copy\'s', () => {
    const copies = { repeatOf: () => 'the other copy', markOf: (s) => s.curation };
    const totals = queueTotals([demo([{}, {}])], copies);
    expect(texts(cardWords({ totals, clips: 0, reasons: [] }))).toEqual(['2 highlights']);
  });

  it('says how many clips are in the project, or that there is other work', () => {
    const inProject = words([{ status: 'Captured' }], 1, ['a highlight with a status']);
    expect(inProject.at(-1)).toMatchObject({ kind: 'project', text: '1 in project' });
    expect(inProject.at(-1).title).toContain('1 Captured');
    expect(inProject.at(-1).title).toContain('a highlight with a status');
    // Work on a highlight that is no clip: a Skip.
    expect(texts(words([{ curation: CURATION.SKIP }], 0, ['a review mark'])).at(-1)).toBe('Has your work');
  });

  it('counts the highlights ticked for the next capture', () => {
    expect(texts(words([{ selected: true }, {}])).at(-1)).toBe('1 for capture');
  });
});

describe('tickText', () => {
  it('counts every tick, and says how many a search or filter hides', () => {
    expect(tickText({ ticked: [], shown: ['a', 'b'], total: 2 })).toBe('None ticked');
    expect(tickText({ ticked: ['a'], shown: ['a', 'b'], total: 2 })).toBe('1 of 2 ticked');
    expect(tickText({ ticked: ['a', 'b', 'c'], shown: ['a'], total: 5 })).toBe('3 of 5 ticked, 2 hidden');
  });
});

describe('footText', () => {
  const totals = queueTotals([demo([{ status: 'Pending', selected: true }, {}])]);

  it('adds up the demos shown, and says so when some are not', () => {
    expect(footText({ totals, total: 1, clips: 1 }).text).toBe('1 demo · 2 highlights · 1 in project');
    expect(footText({ totals, total: 4, clips: 0 }).text).toBe('1 of 4 demos · 2 highlights · 0 in project');
  });

  it('keeps today\'s other totals in its tooltip', () => {
    const { title } = footText({ totals, total: 1, clips: 1 });
    expect(title).toContain('1 Pending');
    expect(title).toContain('Ticked for capture: 1');
  });
});
