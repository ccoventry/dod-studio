// A later repair's Split Maps pieces (`<stem>_repaired-<n>_split…`) count for
// the covered-demos check and Find by Player, as the Rust side counts them
// (demo_split_status.rs, #2425). Its own file, apart from same_highlight.test.js.
import { describe, it, expect } from 'vitest';
import { isSplitPieceOf, splitPieceTable, mapsWithPieces } from './same_highlight.js';

const original = { path: 'E:\\demos\\m.dem', signon_maps: ['dod_armory', 'dod_anzio'] };
const piece = (stem, map) => ({ path: `F:\\pieces\\${stem}.dem`, signon_maps: [map] });
const count = (...pieces) => mapsWithPieces(original, splitPieceTable(pieces));

describe('a later repair\'s pieces', () => {
  it('a second repair\'s pieces count for both maps', () => {
    expect(count(piece('m_repaired-2_split1_armory', 'dod_armory'), piece('m_repaired-2_split2_anzio', 'dod_anzio')))
      .toEqual({ have: 2, of: 2, held: [0, 1] });
    expect(count(piece('M_Repaired-1000_split1_armory', 'dod_armory')).have).toBe(1);
    expect(count(piece('m_repaired-10_split1_armory (2)', 'dod_armory')).have).toBe(1);
  });

  it('a number no repair gives is not one', () => {
    for (const stem of ['m_repaired-x_split1_armory', 'm_repaired-02_split1_armory', 'm_repaired-1_split1_armory',
      'm_repaired-1001_split1_armory']) {
      expect(count(piece(stem, 'dod_armory')).have, stem).toBe(0);
    }
  });

  it('the first repair\'s pieces still count', () => {
    expect(count(piece('m_repaired_split1_armory', 'dod_armory')).have).toBe(1);
  });
});

// Without `repaired` (the same-highlight pairing's callers), a later repair's
// piece is a sibling repair's, not a piece of a queued `x_repaired.dem`: the
// number is read out only with the option (#2425).
describe('a sibling repair\'s piece', () => {
  const xRepaired = { path: 'E:\\demos\\x_repaired.dem', signon_maps: ['dod_armory', 'dod_anzio'] };
  const sibling = piece('x_repaired-2_split1_armory', 'dod_armory');

  it('is no piece of the first repair without the repaired option', () => {
    expect(isSplitPieceOf(sibling, xRepaired)).toBe(false);
  });

  it('counts with it, as both are repairs of one recording', () => {
    expect(isSplitPieceOf(sibling, xRepaired, { repaired: true })).toBe(true);
  });
});
