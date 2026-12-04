import { describe, it, expect, vi } from 'vitest';
import { STRINGS } from './strings.js';
import { ffmpegAppRow } from './setup_window.js';
import { listenFfmpegMissing, FFMPEG_MISSING_TOAST_MS } from './ffmpeg_missing_toast.js';

describe('the picked FFmpeg is not there (#1658)', () => {
  it('the toast names the path and what runs instead, or that nothing can', () => {
    const using = STRINGS.RENDER.ffmpegPickMissing('Z:/a/ffmpeg.exe', 'ffmpeg');
    expect(using).toContain('Z:/a/ffmpeg.exe');
    expect(using).toContain('using ffmpeg');
    expect(using).toContain('Pick it again');
    const none = STRINGS.RENDER.ffmpegPickMissing('Z:/a/ffmpeg.exe', null);
    expect(none).toContain('no other FFmpeg');
  });

  it('the listener toasts a warning for 8 seconds and survives a bad registration', async () => {
    let handler;
    const listen = vi.fn((name, fn) => {
      handler = fn;
      return Promise.resolve();
    });
    const showToast = vi.fn();
    await listenFfmpegMissing({ listen, showToast });
    expect(listen.mock.calls[0][0]).toBe('render_ffmpeg_missing');
    handler({ payload: { picked: 'Z:/a/ffmpeg.exe', using: 'ffmpeg' } });
    expect(showToast).toHaveBeenCalledWith(
      STRINGS.RENDER.ffmpegPickMissing('Z:/a/ffmpeg.exe', 'ffmpeg'),
      'warning',
      FFMPEG_MISSING_TOAST_MS,
    );
    expect(FFMPEG_MISSING_TOAST_MS).toBe(8000);
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    await listenFfmpegMissing({ listen: () => Promise.reject(new Error('no')), showToast });
    expect(err).toHaveBeenCalled();
    err.mockRestore();
  });

  it('Setup names a picked path that is not there, and says PATH only when nothing is picked', () => {
    const S = STRINGS.SETUP;
    const stale = ffmpegAppRow({ appFfmpeg: '', appFfmpegProblem: 'there is no file at "Z:/a/ffmpeg.exe"' }, S);
    expect(stale.kind).toBe('bad');
    expect(stale.text).toContain('Z:/a/ffmpeg.exe');
    const unset = ffmpegAppRow({ appFfmpeg: '', appFfmpegProblem: null }, S);
    expect(unset).toEqual({ kind: 'warn', text: S.FFMPEG_APP_MISSING });
    expect(ffmpegAppRow({ appFfmpeg: 'C:/x/ffmpeg.exe', appFfmpegProblem: null }, S).kind).toBe('ok');
  });
});
