import { describe, it, expect } from 'vitest';
import { applyAnswerToOtherCopy, mergedNotes, restoreAnswers, snapshotAnswers, unchangedSince } from './same_highlight_answer.js';
import { answeredDifferently } from './same_highlight.js';

const row = (extra = {}) => ({ kills: [[1, 1, 'K98']], ...extra });

describe('mergedNotes', () => {
  it('keeps either note alone, one copy of the same note, or both joined', () => {
    expect(mergedNotes('', 'idk.. 3 pistol kills')).toBe('idk.. 3 pistol kills');
    expect(mergedNotes('flick', '')).toBe('flick');
    expect(mergedNotes(' flick ', 'flick')).toBe('flick');
    expect(mergedNotes('note A', 'note B')).toBe('note A / note B');
    expect(mergedNotes('', undefined)).toBe('');
  });

  it('does not join a note again that was joined before, only one that merely starts alike (#1963)', () => {
    expect(mergedNotes('note A / note B', 'note A')).toBe('note A / note B');
    expect(mergedNotes('note B', 'note A / note B')).toBe('note A / note B');
    expect(mergedNotes('note AB', 'note A')).toBe('note AB / note A');
  });
});

describe('applyAnswerToOtherCopy', () => {
  it('puts the mark on the other copy, a Skip unticking it', () => {
    const from = row({ curation: 'Skip', notes: 'no' });
    const to = row({ curation: 'Keep', selected: true });
    applyAnswerToOtherCopy(from, to);
    expect(to).toMatchObject({ curation: 'Skip', notes: 'no', selected: false });
    expect(answeredDifferently(from, to)).toBe(false);
  });

  it('keeps the other copy\'s note when this row has none (the owner\'s real pair)', () => {
    // The piece's row 3 (Skip, no note) against the original's Maybe with a note.
    const piece = row({ curation: 'Skip' });
    const original = row({ curation: 'Maybe', notes: 'idk.. its 3v3 lol.. but 3 pistol kills' });
    applyAnswerToOtherCopy(piece, original);
    expect(original).toMatchObject({ curation: 'Skip', notes: 'idk.. its 3v3 lol.. but 3 pistol kills' });
    expect(piece.notes).toBe('idk.. its 3v3 lol.. but 3 pistol kills');
    expect(answeredDifferently(piece, original)).toBe(false);
  });

  it('keeps both notes, joined, when they differ', () => {
    const from = row({ curation: 'Keep', notes: 'note A' });
    const to = row({ curation: 'Maybe', notes: 'note B' });
    applyAnswerToOtherCopy(from, to);
    expect(from.notes).toBe('note A / note B');
    expect(to.notes).toBe('note A / note B');
  });

  it("keeps the other copy's mark when this row has only a note, and the two agree (#1590)", () => {
    const from = row({ notes: 'flick' });
    const to = row({ curation: 'Keep', selected: true });
    applyAnswerToOtherCopy(from, to);
    expect(to).toMatchObject({ curation: 'Keep', notes: 'flick', selected: true });
    expect(from).toMatchObject({ curation: 'Keep', notes: 'flick' });
    expect(answeredDifferently(from, to)).toBe(false);
  });

  it('a tick then an untick still counts as unchanged for Undo (#1590)', () => {
    const from = row({ curation: 'Keep' });
    const to = row({ curation: 'Maybe' });
    applyAnswerToOtherCopy(from, to);
    const after = snapshotAnswers([from, to]);
    to.selected = true;
    to.selected = false;
    expect(unchangedSince(after)).toBe(true);
    to.curation = 'Skip';
    expect(unchangedSince(after)).toBe(false);
  });

  it('is undone exactly, mark, note and tick on both', () => {
    const from = row({ curation: 'Skip' });
    const to = row({ curation: 'Maybe', notes: 'keep me', selected: true });
    const copyFrom = { ...from };
    const copyTo = { ...to };
    restoreAnswers(applyAnswerToOtherCopy(from, to));
    expect(from).toEqual(copyFrom);
    expect(to).toEqual(copyTo);
  });
});
