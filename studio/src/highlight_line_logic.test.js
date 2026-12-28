import { describe, it, expect } from 'vitest';
import { clipWord, cutText, isThereByTick, killRows, weaponsText } from './highlight_line_logic.js';

const kills = [[100, 1, 'Weapon::Thompson'], [500, 5, 'Weapon::Thompson'], [900, 9, 'Weapon::Colt']];
const streak = (more = {}) => ({ kill_count: 3, kills, viewdemo_times: [61, 65.9, 69], ...more });

describe('what a highlight\'s line says', () => {
  it('its weapons, and how far it is cut', () => {
    expect(weaponsText(streak())).toBe('Thompson ×2 · Colt');
    expect(cutText(streak())).toBe('');
    const cut = streak({ start_index: 1, end_index: 2 });
    expect(weaponsText(cut)).toBe('Thompson · Colt');
    expect(cutText(cut)).toBe('Kills 2–3 of 3');
  });

  it('the scan\'s own line for a highlight from before kills were kept', () => {
    expect(weaponsText({ kill_count: 2, timeline_string: 'K98, K98' })).toBe('K98, K98');
  });

  it('its kills one by one, on the demo player\'s clock, with the ones cut off', () => {
    expect(killRows(streak({ start_index: 1, end_index: 2 }), 100)).toEqual([
      { time: '1:01', weapon: 'Thompson', kept: false }, { time: '1:05', weapon: 'Thompson', kept: true }, { time: '1:09', weapon: 'Colt', kept: true },
    ]);
    expect(killRows({}, 100)).toEqual([]);
  });
});

describe('what it says of the Clips page', () => {
  const clip = { keys: [] };

  it('its status once it has a take, and nothing for a Keep that waits there', () => {
    expect(clipWord(streak({ status: 'Captured', curation: 'Keep' }), clip)).toEqual({ word: 'Captured', status: 'Captured' });
    expect(clipWord(streak({ status: 'Rendered' }), clip).word).toBe('Rendered');
    expect(clipWord(streak({ curation: 'Keep' }), clip)).toBe(null);
    expect(clipWord(streak({ curation: 'Maybe', status: 'Pending' }), clip)).toBe(null);
  });

  it('that it is there for one with no mark, and nothing for one the page doesn\'t list', () => {
    expect(clipWord(streak({ selected: true }), clip)).toEqual({ word: 'In Clips', status: null });
    expect(clipWord(streak({ status: 'Captured' }), null)).toBe(null);
  });

  it('knows when only its tick has it there', () => {
    expect(isThereByTick(streak({ selected: true }), clip)).toBe(true);
    expect(isThereByTick(streak({ selected: true, curation: 'Keep' }), clip)).toBe(false);
    expect(isThereByTick(streak({ selected: true }), { keys: ['s/take1'] })).toBe(false);
    expect(isThereByTick(streak({ selected: true }), null)).toBe(false);
  });
});
