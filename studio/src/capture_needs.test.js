import { describe, it, expect } from 'vitest';
import { askState } from './capture_needs.js';
import { RUN } from './clips_page_logic.js';
import { namesOf } from './strings/capture_needs.js';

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
