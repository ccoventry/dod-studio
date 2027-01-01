import { describe, it, expect, vi, afterEach } from 'vitest';
import { partialTakeMark, fillNameCell } from './partial_take.js';

/** A stand-in for a table cell or span: what `fillNameCell` touches. */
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

describe('partial OBS take mark (#2110)', () => {
  it('shows nothing for a whole take', () => {
    expect(partialTakeMark(null)).toBeNull();
    expect(partialTakeMark(undefined)).toBeNull();
  });

  it('says why each partial take is partial, and that cleanup keeps it', () => {
    const late = partialTakeMark({ why: 'started_late', ms: 605 });
    expect(late.label).toBe('Partial');
    expect(late.title).toContain('OBS started recording 605 ms after the clip began');
    // Review of #2114: a few tens of ms late never reads as 0.0 s.
    const slight = partialTakeMark({ why: 'started_late', ms: 40 }).title;
    expect(slight).toContain('40 ms');
    expect(slight).not.toContain('0.0 s');
    expect(partialTakeMark({ why: 'unreadable' }).title).toContain("state file can't be read");
    expect(late.title).toContain('never removes it by itself');
    expect(partialTakeMark({ why: 'salvaged' }).title).toContain("OBS's stop failed at the clip's end");
    // #2115: the clip the batch's end cut.
    expect(partialTakeMark({ why: 'cut_by_batch_end' }).title).toContain('the batch ended while this clip recorded');
    expect(partialTakeMark({ why: 'cut_by_demo_end' }).title).toContain('its demo stopped playing while this clip was captured');
    expect(partialTakeMark({ why: 'not_stopped' }).title).toContain('never saw OBS stop this recording');
    expect(partialTakeMark({ why: 'sound_unfinished' }).title).toContain('its sound file was never finished');
    // A reason a newer build added is still marked partial.
    expect(partialTakeMark({ why: 'something_new' }).title).toContain('not the whole clip');
  });

  it("puts the mark beside a partial take's name only", () => {
    vi.stubGlobal('document', { createElement: () => fakeEl() });
    const whole = fakeEl();
    fillNameCell(whole, { name: 'clip_a' });
    expect(whole.textContent).toBe('clip_a');
    expect(whole.children).toHaveLength(0);

    const partial = fakeEl();
    fillNameCell(partial, { name: 'clip_b', partial: { why: 'salvaged' } });
    expect(partial.textContent).toBe('clip_b ');
    expect(partial.children).toHaveLength(1);
    const [chip] = partial.children;
    expect(chip.className).toBe('rj-partial');
    expect(chip.textContent).toBe('Partial');
    expect(chip.title).toContain("OBS's stop failed");
  });
});
