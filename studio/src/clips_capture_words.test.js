import { describe, it, expect } from 'vitest';
import { captureLine, captureWith } from './clips_capture_words.js';
import { STRINGS } from './strings.js';

const base = {
  mode: 'frame_sequence', codecLabel: 'Ut Video', obsFps: 60, width: 1280, height: 720, fps: 120,
  commandProfile: { name: '', edited: false }, scheduledCount: 0, bannedCount: 0, decalFlush: true, destinations: true,
  finish: { enabled: true, codecLabel: 'ProRes 422 (2/3 the size of HQ)' },
};
const text = (more) => captureLine({ ...base, ...more }).text;

describe('how the clips are captured, in a line', () => {
  it('says the picture and what it is finished as', () => {
    expect(text()).toBe('Captures 1280×720 at 120 fps, finished as ProRes 422.');
    expect(text({ finish: { enabled: false } })).toBe('Captures 1280×720 at 120 fps.');
    expect(text({ finish: { enabled: true, codecLabel: STRINGS.CAPTURE_SUMMARY.FINISH_KEEP } })).toBe('Captures 1280×720 at 120 fps, kept as captured.');
  });

  it('names OBS and AGR, which has no video to finish', () => {
    expect(text({ mode: 'obs' })).toBe('Captures 1280×720 with OBS at 60 fps, finished as ProRes 422.');
    expect(text({ mode: 'agr', agrFps: 30 })).toBe('Captures for Blender at 30 fps.');
    expect(text({ mode: 'agr', agrFps: 0 })).toBe('Captures for Blender, with no frame rate set.');
  });

  it('says the settings alone beside Capture again', () => {
    expect(captureWith(base)).toBe('1280×720 at 120 fps');
    expect(captureWith({ ...base, mode: 'obs' })).toBe('1280×720 with OBS at 60 fps');
  });

  it('names commands only when there are some', () => {
    expect(text({ commandProfile: { name: 'Clean HUD' }, scheduledCount: 1 }))
      .toBe('Captures 1280×720 at 120 fps, finished as ProRes 422, with the commands of Clean HUD and 1 scheduled command.');
  });

  it("keeps today's whole summary as its tooltip", () => {
    expect(captureLine(base).title).toBe('Frame sequence · 1280×720 @ 120 fps · Commands: none · No scheduled commands · Decals cleared · Finish: ProRes 422 (2/3 the size of HQ)');
    expect(captureLine(base).problems).toEqual([]);
  });

  it('keeps what stops a batch, or its finish, in sight with the way to it', () => {
    const { problems } = captureLine({ ...base, destinations: false, finish: { enabled: true, codecLabel: 'ProRes 422', needs: { ffmpeg: true, folder: false } } });
    expect(problems.map((part) => [part.key, !!part.blocking])).toEqual([['finish', false], ['destination', true]]);
    problems.forEach((part) => expect(part.field).toBeTruthy());
  });
});
