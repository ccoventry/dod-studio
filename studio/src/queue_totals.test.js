import { describe, it, expect, vi } from 'vitest';
vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));
import { queueTotals } from './queue_totals.js';
import { NO_SAME_HIGHLIGHTS } from './queue_same_highlights.js';
import { STRINGS } from './strings.js';

const demos = [
  { streaks: [
    { status: 'Captured', curation: 'Keep', selected: true },
    { status: 'Pending', curation: 'Keep', selected: true },
    { curation: 'Skip' },
  ] },
  { streaks: [{ status: 'Rendered', curation: 'Keep', selected: false }, { status: 'Captured', curation: 'Maybe', selected: true }] },
  { streaks: [] },
];

const counts = (parts) => Object.fromEntries(parts.map((p) => [p.key, p.count]));

describe('queueTotals', () => {
  it('adds up every column the rows show', () => {
    const t = queueTotals(demos);
    expect(t.demos).toBe(3);
    expect(t.highlights).toBe(5);
    expect(t.selected).toBe(3);
    expect(counts(t.status)).toEqual({ Pending: 1, Captured: 2, Rendered: 1 });
    expect(counts(t.review)).toEqual({ Unmarked: 0, Keep: 3, Maybe: 1, Skip: 1 });
  });

  it('counts as the rows do: a copy\'s repeat is not unmarked, a mark shown from a copy counts (#1584)', () => {
    const repeat = { curation: undefined };
    const shown = { curation: undefined };
    const plain = { curation: undefined };
    const same = {
      repeatOf: (s) => (s === repeat ? { curation: 'Keep' } : null),
      markOf: (s) => s.curation || (s === shown ? 'Skip' : undefined),
    };
    const t = queueTotals([{ streaks: [repeat, shown, plain] }], same);
    expect(counts(t.review)).toEqual({ Unmarked: 1, Keep: 0, Maybe: 0, Skip: 1 });
    expect(t.highlights).toBe(3);
  });

  it('counts with no lookups given as with queue_same_highlights.js\'s "no copies known"', () => {
    const mixed = [...demos, { streaks: [{ curation: undefined }, { curation: 'Maybe' }] }];
    expect(queueTotals(mixed)).toEqual(queueTotals(mixed, NO_SAME_HIGHLIGHTS));
  });

  it('is all zeros for no demos', () => {
    const t = queueTotals([]);
    expect([t.demos, t.highlights, t.selected]).toEqual([0, 0, 0]);
    expect(counts(t.status)).toEqual({ Pending: 0, Captured: 0, Rendered: 0 });
  });
});

describe('totalsLabel', () => {
  it('says how many demos, and of how many when filters hide some', () => {
    expect(STRINGS.WORKSPACE.totalsLabel(118, 118)).toBe('Total: 118 demos');
    expect(STRINGS.WORKSPACE.totalsLabel(1, 1)).toBe('Total: 1 demo');
    expect(STRINGS.WORKSPACE.totalsLabel(40, 158)).toBe('Total: 40 of 158 demos');
  });
});
