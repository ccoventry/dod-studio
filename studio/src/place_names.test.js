import { afterEach, describe, expect, it, vi } from 'vitest';
import { placesNow } from './place_names.js';
import { STRINGS } from './strings.js';

const look = (isNew) => vi.stubGlobal('document', { documentElement: { classList: { contains: () => isNew } } });
afterEach(() => vi.unstubAllGlobals());

describe('where a message says a setting is', () => {
  it('is a section of Settings in the new look', () => {
    look(true);
    expect(placesNow(STRINGS.CAPTURE.PATHS_MISSING_WARNING)).toBe('Set hl.exe and hlae.exe on Settings → Game (marked in red) before starting a capture.');
    expect(placesNow(STRINGS.CAPTURE.NO_CAPTURE_OUTPUT_DIR)).toBe('Add a Capture Output folder on Settings → Where files go first.');
    expect(placesNow("the HLAE FFmpeg row on Configuration's Paths tab)")).toBe('the HLAE FFmpeg row on Settings → Game)');
    expect(placesNow('Change it in Configuration > Players.')).toBe('Change it in Players and sprays.');
  });

  it('stays as written in today’s', () => {
    look(false);
    expect(placesNow(STRINGS.CAPTURE.PATHS_MISSING_WARNING)).toBe(STRINGS.CAPTURE.PATHS_MISSING_WARNING);
  });

  it('leaves no message naming a tab the new look lacks', () => {
    look(true);
    const texts = [];
    const walk = (value) => {
      if (typeof value === 'string') texts.push(value);
      else if (value && typeof value === 'object') Object.values(value).forEach(walk);
    };
    walk([STRINGS.CAPTURE, STRINGS.FINISH, STRINGS.FINISH_NEEDS, STRINGS.RENDER, STRINGS.BLENDER, STRINGS.OVERVIEWS, STRINGS.HIGHLIGHTS]);
    expect(texts.length).toBeGreaterThan(100);
    expect(texts.map(placesNow).filter((text) => /Configuration(?:'s| →| >)/.test(text))).toEqual([]);
  });
});
