// The new look's own words in today's windows (pop_ups.js): swapped in while it is on,
// today's back on hide, and nothing a window filled in by itself touched.
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { createPopUps, wordsFor } from './pop_ups.js';
import { STRINGS } from './strings.js';

const part = (key, textContent = wordsFor(key, STRINGS)) => ({ dataset: { str: key }, textContent });
let title;
let status;
let recover;
let observers;

beforeEach(() => {
  title = part('PROCESS_DETECTOR_MODAL.TITLE');
  status = part('UPDATE_MODAL.STATUS_UP_TO_DATE', 'Downloading 41 MB of 96 MB');
  recover = {
    dataset: { strAriaLabel: 'RENDER_RECOVERY_MODAL.RECOVER_BUTTON_LABEL' },
    setAttribute(name, words) { this[name] = words; },
  };
  observers = [];
  vi.stubGlobal('document', {
    querySelectorAll: (selector) => {
      if (selector.endsWith('[data-str-aria-label]')) return [recover];
      return selector.startsWith('.modal') ? [title, status] : [title];
    },
  });
  vi.stubGlobal('MutationObserver', class {
    constructor(changed) { this.changed = changed; this.seen = []; observers.push(this); }
    observe(target) { this.seen.push(target); }
    disconnect() { this.seen = []; }
  });
});
afterEach(() => vi.unstubAllGlobals());

it('every word of the new look stands in for one of today’s', () => {
  for (const [area, words] of Object.entries(STRINGS.POP_UPS)) {
    for (const name of Object.keys(words)) expect(wordsFor(`${area}.${name}`, STRINGS), `${area}.${name}`).toBeTypeOf('string');
  }
});

describe('createPopUps', () => {
  it('swaps its words in and puts today’s back, leaving a line a window filled in', () => {
    const popUps = createPopUps();
    popUps.show();
    expect(title.textContent).toBe('The game is already open');
    popUps.hide();
    expect(title.textContent).toBe(STRINGS.PROCESS_DETECTOR_MODAL.TITLE);
    expect(status.textContent).toBe('Downloading 41 MB of 96 MB');
  });

  it('names a button for a screen reader by the words it shows, in either look', () => {
    const popUps = createPopUps();
    popUps.show();
    expect(recover['aria-label']).toBe(STRINGS.POP_UPS.RENDER_RECOVERY_MODAL.RECOVER_BUTTON);
    popUps.hide();
    expect(recover['aria-label']).toBe('Recover Render Batch');
    expect(STRINGS.RENDER_RECOVERY_MODAL.RECOVER_BUTTON).toContain(recover['aria-label']);
  });

  it('keeps its words when the window is worded again for a batch', () => {
    createPopUps().show();
    const [observer] = observers;
    expect(observer.seen).toEqual([title]);
    title.dataset.str = 'PROCESS_DETECTOR_MODAL.BODY_BATCH';
    title.textContent = STRINGS.PROCESS_DETECTOR_MODAL.BODY_BATCH;
    observer.changed([{ target: title }]);
    expect(title.textContent).toBe(STRINGS.POP_UPS.PROCESS_DETECTOR_MODAL.BODY_BATCH);
  });

  it('hide does nothing before show', () => {
    title.textContent = 'x';
    createPopUps().hide();
    expect(title.textContent).toBe('x');
  });
});
