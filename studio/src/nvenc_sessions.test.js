import { describe, it, expect, vi } from 'vitest';
import { NVENC_CODECS, isNvencCodec, nvencSessionWarning, createChangeWarner } from './nvenc_sessions.js';
import { STRINGS } from './strings.js';

describe('nvencSessionWarning', () => {
  it('warns for each NVENC choice above three renders at once', () => {
    for (const codec of ['h264_nvenc', 'hevc_nvenc']) {
      expect(nvencSessionWarning([codec], 4)).toBe(STRINGS.RENDER.nvencWarning(4));
    }
    expect(NVENC_CODECS).toEqual(['h264_nvenc', 'hevc_nvenc']);
  });

  it('does not warn for ProRes, or for NVENC at three', () => {
    expect(nvencSessionWarning(['prores_422', 'h264'], 8)).toBe('');
    expect(nvencSessionWarning(['hevc_nvenc'], 3)).toBe('');
    expect(nvencSessionWarning(['hevc_nvenc'], 0)).toBe('');
    expect(isNvencCodec('prores')).toBe(false);
  });

  it('a_render_tab_batch_is_not_warned_for_a_finish_codec', () => {
    // Start Render Batch passes its own codec only; a finish codec on NVENC
    // does not make a ProRes batch warn (#1853).
    expect(nvencSessionWarning(['prores_422'], 6)).toBe('');
  });
});

describe('createChangeWarner', () => {
  it('shows the warning once while it holds, and again after it cleared', () => {
    const show = vi.fn();
    const check = createChangeWarner(show);
    check(['prores_422', 'hevc_nvenc'], 6);
    check(['prores_422', 'hevc_nvenc'], 6); // an unrelated picker changed
    check(['prores_lt', 'hevc_nvenc'], 7);
    expect(show).toHaveBeenCalledTimes(1);
    expect(show).toHaveBeenCalledWith(STRINGS.RENDER.nvencWarning(6));
    check(['prores_422'], 6);
    check(['hevc_nvenc'], 6);
    expect(show).toHaveBeenCalledTimes(2);
  });

  it('stays silent for a ProRes-only setup', () => {
    const show = vi.fn();
    const check = createChangeWarner(show);
    check(['prores_422', 'prores_lt'], 8);
    expect(show).not.toHaveBeenCalled();
  });
});
