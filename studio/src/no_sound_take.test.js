import { describe, it, expect, vi, afterEach } from 'vitest';
import { noSoundMark, appendNoSoundMark } from './no_sound_take.js';
import { fillNameCell } from './partial_take.js';

/** A stand-in for a table cell or span: what the name cell's fillers touch. */
function fakeEl() {
  return {
    textContent: '',
    className: '',
    title: '',
    children: [],
    append(...items) {
      for (const item of items) {
        if (typeof item === 'string') this.textContent += item;
        else this.children.push(item);
      }
    },
  };
}

afterEach(() => vi.unstubAllGlobals());

describe('no-sound take mark (#2300)', () => {
  it('shows nothing for a take with sound', () => {
    expect(noSoundMark({ name: 'a' })).toBeNull();
    expect(noSoundMark({ name: 'a', has_no_sound: false })).toBeNull();
    expect(noSoundMark(null)).toBeNull();
  });

  it('says the take has no sound, why, and that it renders silent', () => {
    const mark = noSoundMark({ has_no_sound: true });
    expect(mark.label).toBe('No sound');
    expect(mark.title).toContain('mirv_movie_export_sound');
    expect(mark.title).toContain('silent sound track');
  });

  it("puts the mark beside a silent take's name, after a partial mark", () => {
    vi.stubGlobal('document', { createElement: () => fakeEl() });
    const withSound = fakeEl();
    fillNameCell(withSound, { name: 'clip_a' });
    appendNoSoundMark(withSound, { name: 'clip_a' });
    expect(withSound.textContent).toBe('clip_a');
    expect(withSound.children).toHaveLength(0);

    const silent = fakeEl();
    const job = { name: 'clip_b', has_no_sound: true, partial: { why: 'salvaged' } };
    fillNameCell(silent, job);
    appendNoSoundMark(silent, job);
    expect(silent.children.map((c) => c.className)).toEqual(['rj-partial', 'rj-no-sound']);
    expect(silent.children[1].textContent).toBe('No sound');

    // No cell: nothing to do, and no error.
    expect(() => appendNoSoundMark(null, job)).not.toThrow();
  });
});
