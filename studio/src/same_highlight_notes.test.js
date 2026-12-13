import { describe, it, expect } from 'vitest';
import { sameHighlightNote } from './same_highlight_notes.js';

const other = { path: 'C:\\demos\\a-long-name_split1_tensions.dem', streaks: [] };
const none = { repeatOf: () => null, conflictOf: () => null, answeredElsewhereOf: () => null };
const text = (html) => html.replace(/<button.*?<\/button>/, '').replace(/<[^>]+>/g, '').trim();
const note = (streak, same) => sameHighlightNote(streak, { ...none, ...same }, () => true);
const conflict = (streak, copy) => text(note(streak, { conflictOf: () => ({ other: copy, otherDemo: other }) }));
const NAME = 'a-long-name_split1_tensions';

describe('sameHighlightNote', () => {
  it('says what the other copy has, then its name (#1963)', () => {
    expect(conflict({ curation: 'Skip' }, { curation: 'Keep' })).toBe(`⚠ Marked Keep in the other copy ${NAME}`);
    expect(conflict({ curation: 'Skip', notes: 'a' }, { notes: 'b' })).toBe(`⚠ Not marked in the other copy ${NAME}`);
    expect(conflict({ curation: 'Keep', notes: 'a' }, { curation: 'Keep', notes: 'b' })).toBe(`⚠ Different note in the other copy ${NAME}`);
    expect(conflict({ curation: 'Keep', notes: ' ' }, { curation: 'Keep', notes: 'b' })).toBe(`⚠ Has a note in the other copy ${NAME}`);
    expect(conflict({ curation: 'Keep', notes: 'a' }, { curation: 'Keep' })).toBe(`⚠ No note in the other copy ${NAME}`);
  });

  it('puts the end of the name where it is never cut', () => {
    const html = note({}, { answeredElsewhereOf: () => ({ demo: other, curation: 'Maybe', notes: '' }) });
    expect(text(html)).toBe(`Marked Maybe in ${NAME}`);
    expect(html).toContain('<span class="same-highlight-name-start">a-long-name_split1_te</span><span>nsions</span>');
  });

  it('escapes a name, and gives nothing for a highlight in one copy', () => {
    const odd = { path: 'C:\\demos\\a&b.dem', streaks: [] };
    expect(note({}, { answeredElsewhereOf: () => ({ demo: odd, curation: 'Keep', notes: '' }) })).toContain('a&amp;b');
    expect(note({}, {})).toBe('');
  });
});
