import { describe, it, expect } from 'vitest';
import { takeShortfall, takesShortfallToast } from './takes_shortfall_toast.js';

const taken = (n) => Array.from({ length: n }, () => ({ captured: true }));
const unreached = (n) => Array.from({ length: n }, () => ({ captured: false, not_reached: true }));
const missing = (n) => Array.from({ length: n }, () => ({ captured: false }));
const cut = (cutBy = 'cancel') => ({ captured: false, cut_short: true, cut_by: cutBy });
/** A take its own files show partial, for `cause` (#2014). */
const partialTake = (cause) => ({
  captured: false, cut_short: true, short_take: { cause, video_secs: 3, audio_secs: 3 },
});

/** A verified payload of `blocks`, ended by `endedBy`. */
function payload(blocks, endedBy = 'cancel') {
  return { ended_by: endedBy, blocks };
}

describe('takeShortfall', () => {
  it('counts unreached clips apart from missing ones', () => {
    const p = payload([...taken(1), ...missing(1), cut(), ...unreached(2)]);
    expect(takeShortfall(p, 1, 5)).toMatchObject({ missing: 1, cutShort: 1, notReached: 2, endedBy: 'cancel' });
  });
});

describe('takesShortfallToast (#1434)', () => {
  it("is info, not error, for a Cancel that cut one clip and left the rest unreached (the issue's case)", () => {
    const p = payload([...taken(174), cut(), ...unreached(165)]);
    expect(takesShortfallToast(p, 174, 340)).toEqual({
      text: '174/340 takes found on disk — 165 not reached (batch cancelled), 1 cut short by Cancel (partial take, not captured).',
      type: 'info',
    });
  });

  it('is info for a Cancel between clips', () => {
    const p = payload([...taken(1), ...unreached(2)]);
    expect(takesShortfallToast(p, 1, 3)).toEqual({ text: '1/3 takes found on disk — 2 not reached (batch cancelled).', type: 'info' });
  });

  it('stays an error when a take the batch reached is missing', () => {
    const p = payload([...taken(1), ...missing(1), ...unreached(1)]);
    expect(takesShortfallToast(p, 1, 3)).toEqual({
      text: '1/3 takes found on disk — 1 missing, 1 not reached (batch cancelled).',
      type: 'error',
    });
  });

  it('stays an error when the game closing, not the user, ended the batch', () => {
    const p = payload([...taken(1), cut('game_closed'), ...unreached(1)], 'game_closed');
    expect(takesShortfallToast(p, 1, 3)).toEqual({
      text: '1/3 takes found on disk — 1 not reached (the game closed), 1 cut short when the game closed (partial take, not captured).',
      type: 'error',
    });
  });

  it('stays an error for a failed clip or a take that stops early', () => {
    const failed = payload([...taken(1), { captured: false, clip_verdict: { failed: 'no_start' } }]);
    expect(takesShortfallToast(failed, 1, 2).type).toBe('error');
    const short = payload([...taken(1), { captured: false, cut_short: true, short_take: { video_secs: 1, audio_secs: 5 } }]);
    expect(takesShortfallToast(short, 1, 2).type).toBe('error');
  });

  it('is info when the user had it stop after a clip', () => {
    const p = payload([...taken(3), ...unreached(6)], 'after_clip');
    expect(takesShortfallToast(p, 3, 9)).toEqual({ text: '3/9 takes found on disk — 6 not reached (the batch was stopped after a clip).', type: 'info' });
  });

  // #1685: a stop for room is a warning, not the info of a Cancel and not an error.
  it('is a warning when Render While Capturing stopped the batch for room', () => {
    const p = payload([...taken(12), cut('room'), ...unreached(18)], 'room');
    expect(takesShortfallToast(p, 12, 31)).toEqual({
      text: '12/31 takes found on disk — 18 not reached (the batch stopped for lack of room), 1 cut short when the batch stopped for lack of room (partial take, not captured).',
      type: 'warning',
    });
    expect(takesShortfallToast(payload([...taken(1), ...missing(1), ...unreached(1)], 'room'), 1, 3).type).toBe('error');
    expect(takesShortfallToast(payload([...taken(1), cut('stopped'), ...unreached(1)], 'stopped'), 1, 3).type).toBe('error');
  });

  // #2014: a stop for an unplugged capture drive is a warning too, and says the drive.
  it('is a warning naming the drive when the batch stopped for a gone capture drive', () => {
    const p = payload([...taken(1), ...unreached(1)], 'drive_gone');
    expect(takesShortfallToast(p, 1, 2)).toEqual({
      text: '1/2 takes found on disk — 1 not reached (the batch stopped because a capture drive was unplugged).',
      type: 'warning',
    });
  });

  it('stays a warning when that stop cut a clip short', () => {
    const p = payload([...taken(1), cut('drive_gone'), ...unreached(1)], 'drive_gone');
    expect(takesShortfallToast(p, 1, 3)).toEqual({
      text: '1/3 takes found on disk — 1 not reached (the batch stopped because a capture drive was unplugged), 1 cut short when the batch stopped because a capture drive was unplugged (partial take, not captured).',
      type: 'warning',
    });
  });

  // #2014: a take cut by a drive that went is named so, not
  // as video that stops early.
  it('names a take whose capture drive went away, as an error', () => {
    const p = payload([...taken(1), partialTake('drive_went')], 'complete');
    expect(takesShortfallToast(p, 1, 2)).toEqual({
      text: '1/2 takes found on disk — 1 whose capture drive went away before the take was finished (partial take, not captured).',
      type: 'error',
    });
  });

  it("is an error that says why for a direct-to-video take whose FFmpeg never started, not counted missing (#2082)", () => {
    const p = payload([...taken(1), { captured: false, no_video: true }], null);
    expect(takeShortfall(p, 1, 2)).toMatchObject({ noVideo: 1, missing: 0 });
    expect(takesShortfallToast(p, 1, 2)).toEqual({
      text: "1/2 takes found on disk — 1 with no video, HLAE's FFmpeg never started: check HLAE's ffmpeg.ini path (not captured).",
      type: 'error',
    });
  });

  it('names a take cut off mid-recording, as an error', () => {
    const p = payload([...taken(1), partialTake('cut_off')], 'complete');
    expect(takesShortfallToast(p, 1, 2)).toEqual({
      text: '1/2 takes found on disk — 1 cut off mid-recording (partial take, not captured).',
      type: 'error',
    });
  });

  it("is an error that says why for an OBS take salvaged after OBS's stop failed, not counted missing (#2066)", () => {
    const p = payload([...taken(1), { captured: false, obs_salvaged: true }], null);
    expect(takeShortfall(p, 1, 2)).toMatchObject({ obsSalvaged: 1, missing: 0 });
    expect(takesShortfallToast(p, 1, 2)).toEqual({
      text: "1/2 takes found on disk — 1 where OBS's stop failed at the clip's end (may be cut off, not captured).",
      type: 'error',
    });
  });

  it('counts a take with no frames as video that stops early', () => {
    const p = payload([...taken(1), partialTake('no_frames')], 'complete');
    expect(takeShortfall(p, 1, 2)).toMatchObject({ stoppedEarly: 1, cutOff: 0, driveWent: 0, missing: 0 });
  });

  it('counts a partial take without a cause as video that stops early', () => {
    const p = payload([...taken(1), partialTake(undefined)], 'complete');
    expect(takeShortfall(p, 1, 2)).toMatchObject({ stoppedEarly: 1, cutOff: 0, driveWent: 0, missing: 0 });
  });

  it('counts each clip of a cancelled batch with no FFmpeg once: no video, cut short, not reached (#2082)', () => {
    const p = payload([{ captured: false, no_video: true }, cut(), ...unreached(1)]);
    expect(takeShortfall(p, 0, 3)).toMatchObject({ noVideo: 1, cutShort: 1, notReached: 1, missing: 0 });
    expect(takesShortfallToast(p, 0, 3).type).toBe('error');
  });

  it('is info for a Cancel that cut a clip before its video appeared: the backend says cut short, not no video (#2082)', () => {
    const p = payload([...taken(1), cut(), ...unreached(1)]);
    expect(takesShortfallToast(p, 1, 3).type).toBe('info');
  });

  it('is an error for a complete batch missing a take, as before', () => {
    const p = payload([...taken(1), ...missing(1)], 'cancel');
    expect(takesShortfallToast(p, 1, 2)).toEqual({ text: '1/2 takes found on disk — 1 missing.', type: 'error' });
  });
});
