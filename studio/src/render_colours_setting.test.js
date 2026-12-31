import { describe, it, expect, vi, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';
import {
  COLOURS, coloursFrom, readRenderColours, applyRenderColours, startRenderColours,
} from './render_colours_setting.js';

/** A stand-in list that runs its change listener on `pick()`. */
function stubList(value) {
  let onChange = null;
  const list = {
    value,
    addEventListener: (type, fn) => { if (type === 'change') onChange = fn; },
    pick(picked) { list.value = picked; onChange?.(); },
  };
  vi.stubGlobal('document', { querySelector: (sel) => (sel === '#render-colours-select' ? list : null) });
  return list;
}

describe('Render colours (#2128)', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('is the old output unless the settings file says BT.709', () => {
    expect(coloursFrom('bt709')).toBe(COLOURS.BT709);
    for (const value of ['untagged', undefined, null, 'a newer build\'s value']) {
      expect(coloursFrom(value)).toBe(COLOURS.OLD);
    }
  });

  it('offers the ids the backend reads', () => {
    const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
    const list = html.match(/<select id="render-colours-select">([\s\S]*?)<\/select>/)[1];
    const offered = [...list.matchAll(/<option value="(\w+)"/g)].map((m) => m[1]);
    expect(offered).toEqual([COLOURS.BT709, COLOURS.OLD]);
    const config = readFileSync(new URL('../../native/src/hlcr/config.rs', import.meta.url), 'utf8');
    for (const id of offered) expect(config).toMatch(new RegExp(`Self::\\w+ => "${id}",`));
  });

  it('shows the loaded value and saves what is picked', () => {
    const list = stubList('bt709');
    applyRenderColours('untagged');
    expect(list.value).toBe('untagged');
    const persist = vi.fn();
    startRenderColours({ persist });
    list.pick('bt709');
    expect(persist).toHaveBeenCalledTimes(1);
    expect(readRenderColours()).toBe('bt709');
  });

  it('saves the last loaded value when the list is not on the page', () => {
    vi.stubGlobal('document', { querySelector: () => null });
    applyRenderColours('bt709');
    expect(readRenderColours()).toBe('bt709');
  });
});
