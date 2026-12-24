import { describe, it, expect } from 'vitest';
import { setSelectKeeping, selectValueKeeping } from './select_keep.js';

/** Enough of a <select> for the module: options, a value that blanks when
 *  set to one it doesn't offer, and change listeners. */
function fakeSelect(values, initial = values[0]) {
  const listeners = [];
  let value = initial;
  return {
    options: values.map((v) => ({ value: v })),
    get value() { return value; },
    set value(v) { value = values.includes(v) ? v : ''; },
    addEventListener(name, fn) { if (name === 'change') listeners.push(fn); },
    pick(v) { this.value = v; listeners.forEach((fn) => fn()); },
  };
}

describe('select_keep (#1580)', () => {
  it('an offered value is set and saved as itself', () => {
    const s = fakeSelect(['prores', 'prores_422', 'h264']);
    setSelectKeeping(s, 'h264', 'prores_422');
    expect(s.value).toBe('h264');
    expect(selectValueKeeping(s, 'prores_422')).toBe('h264');
  });

  it("a newer build's value shows the fallback and is saved back", () => {
    const s = fakeSelect(['prores', 'h264'], 'prores');
    setSelectKeeping(s, 'av1_future', 'h264');
    expect(s.value).toBe('h264');
    expect(selectValueKeeping(s, 'prores')).toBe('av1_future');
  });

  it('without a fallback the select stays as it was', () => {
    const s = fakeSelect(['render_tab', 'source_copy'], 'render_tab');
    setSelectKeeping(s, 'future_codec');
    expect(s.value).toBe('render_tab');
    expect(selectValueKeeping(s, 'render_tab')).toBe('future_codec');
  });

  it("the user's pick replaces the kept value", () => {
    const s = fakeSelect(['prores', 'h264'], 'prores');
    setSelectKeeping(s, 'av1_future', 'prores');
    s.pick('h264');
    expect(selectValueKeeping(s, 'prores')).toBe('h264');
  });

  it('a later load forgets an earlier kept value', () => {
    const s = fakeSelect(['prores', 'h264'], 'prores');
    setSelectKeeping(s, 'av1_future', 'prores');
    setSelectKeeping(s, 'h264', 'prores');
    expect(selectValueKeeping(s, 'prores')).toBe('h264');
  });

  it('nothing saved shows the fallback and keeps nothing', () => {
    const s = fakeSelect(['small', 'standard'], 'small');
    setSelectKeeping(s, '', 'standard');
    expect(s.value).toBe('standard');
    expect(selectValueKeeping(s, '')).toBe('standard');
    setSelectKeeping(s, undefined, 'standard');
    expect(selectValueKeeping(s, '')).toBe('standard');
  });

  it('no select: the fallback', () => {
    setSelectKeeping(null, 'x', 'y');
    expect(selectValueKeeping(null, 'y')).toBe('y');
  });
});

describe('select_keep: a value set by code (#1580 review)', () => {
  it('is saved as what the select shows', () => {
    const s = fakeSelect(['prores', 'h264'], 'prores');
    setSelectKeeping(s, 'av1_future', 'prores');
    s.value = 'h264';
    expect(selectValueKeeping(s, 'prores')).toBe('h264');
  });
});

/** A <select> with a document, so the kept value gets an option of its own:
 *  the selected option is an index, `value` is the selected option's, and
 *  setting `value` selects the first option that has it. */
function domSelect(values, initial = values[0]) {
  const listeners = [];
  const select = {
    options: values.map((v) => ({ value: v, textContent: `Label ${v}`, remove() { select.options.splice(select.options.indexOf(this), 1); if (select.selectedIndex >= select.options.length) select.selectedIndex = 0; } })),
    selectedIndex: values.indexOf(initial),
    ownerDocument: { createElement: () => ({ value: '', textContent: '', remove() { select.options.splice(select.options.indexOf(this), 1); if (select.selectedIndex >= select.options.length) select.selectedIndex = 0; } }) },
    add(option) { select.options.push(option); },
    get value() { return select.options[select.selectedIndex]?.value ?? ''; },
    set value(v) { select.selectedIndex = select.options.findIndex((o) => o.value === v); },
    addEventListener(name, fn) { if (name === 'change') listeners.push(fn); },
    pick(index) { select.selectedIndex = index; listeners.forEach((fn) => fn()); },
  };
  return select;
}

describe('select_keep: an option of its own for the kept value (#1623)', () => {
  it('shows an extra option that reads as the fallback and saves the kept value', () => {
    const s = domSelect(['prores', 'h264'], 'prores');
    setSelectKeeping(s, 'av1_future', 'h264');
    expect(s.options).toHaveLength(3);
    expect(s.value).toBe('h264');
    expect(selectValueKeeping(s, 'prores')).toBe('av1_future');
  });

  it("the player can pick the fallback's own option to change the setting", () => {
    const s = domSelect(['prores', 'h264'], 'prores');
    setSelectKeeping(s, 'av1_future', 'h264');
    s.pick(1);
    expect(selectValueKeeping(s, 'prores')).toBe('h264');
    expect(s.options).toHaveLength(2);
  });

  it('code setting the select to the option it showed does not bring the kept value back', () => {
    const s = domSelect(['prores', 'h264'], 'prores');
    setSelectKeeping(s, 'av1_future', 'h264');
    s.value = 'h264';
    expect(selectValueKeeping(s, 'prores')).toBe('h264');
  });

  it('a later load removes the extra option', () => {
    const s = domSelect(['prores', 'h264'], 'prores');
    setSelectKeeping(s, 'av1_future', 'h264');
    setSelectKeeping(s, 'prores', 'h264');
    expect(s.options).toHaveLength(2);
    expect(selectValueKeeping(s, 'h264')).toBe('prores');
  });
});

describe('select_keep: the extra option on a select that reloads or is set by code (#1623 review)', () => {
  it('says which option is in use and which value is saved by another version', () => {
    const s = domSelect(['prores', 'h264'], 'prores');
    setSelectKeeping(s, 'av1_future', 'h264');
    expect(s.options[2].textContent).toBe('Label h264 (in use; "av1_future" is saved by another version)');
  });

  it('a second load with no fallback keeps the value in use rather than the first option', () => {
    const s = domSelect(['render_tab', 'source_copy'], 'source_copy');
    setSelectKeeping(s, 'future_codec');
    setSelectKeeping(s, 'future_codec');
    expect(s.value).toBe('source_copy');
    expect(selectValueKeeping(s, 'render_tab')).toBe('future_codec');
    expect(s.options).toHaveLength(3);
  });

  it('picking the extra option after code set the select elsewhere keeps the saved value', () => {
    const s = domSelect(['prores', 'h264'], 'prores');
    setSelectKeeping(s, 'av1_future', 'h264');
    s.value = 'prores';
    s.pick(2);
    expect(s.options).toHaveLength(3);
    expect(selectValueKeeping(s, 'prores')).toBe('av1_future');
  });
});
