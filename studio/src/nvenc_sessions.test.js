import { describe, it, expect } from 'vitest';
import { NVENC_CODECS, isNvencCodec, nvencSessionWarning, codecsInUse } from './nvenc_sessions.js';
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
});

describe('codecsInUse', () => {
  const finish = { obs: 'source_copy', video: 'hevc_nvenc', frames: 'render_tab' };

  it('counts a Finish Clips codec only while finishing is on (#1853)', () => {
    const on = codecsInUse({ renderCodec: 'prores_422', finishEnabled: true, finish });
    expect(on).toContain('hevc_nvenc');
    expect(nvencSessionWarning(on, 6)).toBe(STRINGS.RENDER.nvencWarning(6));
    const off = codecsInUse({ renderCodec: 'prores_422', finishEnabled: false, finish });
    expect(off).toEqual(['prores_422']);
    expect(nvencSessionWarning(off, 6)).toBe('');
  });

  it('follows "Same as the Codec setting above" to the Render tab codec', () => {
    const used = codecsInUse({
      renderCodec: 'h264_nvenc',
      finishEnabled: true,
      finish: { obs: 'source_copy', video: 'render_tab', frames: 'render_tab' },
    });
    expect(used.filter(isNvencCodec)).toHaveLength(3);
  });
});
