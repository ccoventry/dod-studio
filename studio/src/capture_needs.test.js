import { describe, it, expect, vi, afterEach } from 'vitest';
import { askForMissing, askState } from './capture_needs.js';
import { RUN } from './clips_page_logic.js';
import { shareSetup } from './setup_shared.js';
import { namesOf } from './strings/capture_needs.js';

vi.mock('./ipc_bridge.js', () => ({ logFrontendEvent: vi.fn() }));

const NO_ROOM = 'Not enough free space.';

describe('askState', () => {
  const state = (mode, missing, notReady = '') => askState({ mode, missing, notReady });

  it('goes on once nothing is missing', () => {
    expect(state(RUN.CAPTURE, ['captures'])).toEqual({ go: false, why: '', onlyCapture: false });
    expect(state(RUN.CAPTURE, [])).toEqual({ go: true, why: '', onlyCapture: false });
  });

  it('says why a capture still can’t start only once the folders are there', () => {
    expect(state(RUN.CAPTURE, ['captures'], NO_ROOM).why).toBe('');
    expect(state(RUN.CAPTURE, [], NO_ROOM)).toEqual({ go: false, why: NO_ROOM, onlyCapture: false });
  });

  it('can only capture while just the clip folder is missing', () => {
    expect(state(RUN.CAPTURE_AND_RENDER, ['renders']).onlyCapture).toBe(true);
    expect(state(RUN.CAPTURE_AND_RENDER, ['captures', 'renders']).onlyCapture).toBe(false);
    expect(state(RUN.CAPTURE_AND_RENDER, ['renders'], NO_ROOM)).toEqual({ go: false, why: NO_ROOM, onlyCapture: false });
    expect(state(RUN.RENDER, ['renders']).onlyCapture).toBe(false);
  });
});

describe('namesOf', () => {
  it('lists the missing steps as a sentence does', () => {
    expect(namesOf(['hlae'])).toBe('HLAE');
    expect(namesOf(['hlae', 'captures', 'renders'])).toBe('HLAE, a capture folder and a folder for finished clips');
  });
});

describe('the question for what is missing', () => {
  afterEach(() => {
    shareSetup(null);
    vi.unstubAllGlobals();
  });

  /** Asks for a folder, over or under another window, and presses Esc: whether it closed. */
  function closesOnEsc({ otherIsAbove }) {
    const node = () => ({
      style: {}, dataset: {}, classList: { toggle() {} }, isConnected: true,
      append() {}, setAttribute() {}, addEventListener() {}, focus() {}, getClientRects: () => [{}],
      compareDocumentPosition: () => (otherIsAbove ? 4 : 2),
      remove() { this.removed = true; },
    });
    let asked;
    let onKey;
    vi.stubGlobal('window', { addEventListener: (_type, run) => { onKey = run; }, removeEventListener() {} });
    vi.stubGlobal('document', {
      createElement: node, querySelectorAll: () => [node()], body: { append: (modal) => { asked = modal; } },
    });
    shareSetup({ missing: () => ['renders'], valueOf: () => '' });
    askForMissing({ mode: RUN.RENDER, label: 'Render', run() {} });
    onKey({ key: 'Escape', stopImmediatePropagation() {} });
    return !!asked.removed;
  }

  it('closes on Esc with another window open beneath it, and not with one over it (part of #2273)', () => {
    expect(closesOnEsc({ otherIsAbove: false })).toBe(true);
    expect(closesOnEsc({ otherIsAbove: true })).toBe(false);
  });
});
