// The arrow on a highlight's card that opens its capture history is a glyph: a
// screen reader reads its name instead (part of #2273). What the list says is
// capture_history_logic.test.js's.
import { it, expect, vi, afterEach } from 'vitest';
import { STRINGS } from './strings.js';

vi.mock('./capture_history_logic.js', () => ({ capturesOf: () => [{}] }));
const { createCaptureHistory } = await import('./capture_history.js');

afterEach(() => vi.unstubAllGlobals());

it('names the arrow for a screen reader', () => {
  const attributes = {};
  vi.stubGlobal('document', {
    createElement: () => ({ setAttribute: (name, value) => { attributes[name] = value; }, addEventListener: () => {} }),
  });
  let toggle;
  const card = { querySelector: () => ({ prepend: (node) => { toggle = node; } }) };
  createCaptureHistory({ getTakeIndex: () => ({}) }).attach(card, { path: 'a.dem' }, { kills: [] });
  expect(toggle.textContent).toBe('▸');
  expect(attributes).toEqual({ 'aria-label': STRINGS.CAPTURE_HISTORY.TOGGLE_TITLE, 'aria-expanded': 'false' });
});
