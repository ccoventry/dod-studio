import { describe, it, expect } from 'vitest';
import { codecHint, startCodecHint, startFinishCodecHints } from './codec_hint.js';
import { STRINGS } from './strings.js';

describe('codecHint', () => {
  it('has its own line for each ProRes choice', () => {
    const hints = ['prores', 'prores_422', 'prores_lt', 'prores_4444'].map(codecHint);
    hints.forEach((h) => expect(h).toBeTruthy());
    expect(new Set(hints).size).toBe(4);
    expect(codecHint('prores')).toBe(STRINGS.RENDER.CODEC_HINT_PRORES);
  });

  it('has its own line for each Uncompressed choice', () => {
    const hints = ['uncompressed', 'uncompressed_rgb'].map(codecHint);
    hints.forEach((h) => expect(h).toBeTruthy());
    expect(new Set(hints).size).toBe(2);
  });

  it('has its own line for each NVENC choice', () => {
    expect(codecHint('h264_nvenc')).toBe(STRINGS.RENDER.CODEC_HINT_H264_NVENC);
    expect(codecHint('hevc_nvenc')).toBe(STRINGS.RENDER.CODEC_HINT_HEVC_NVENC);
    expect(codecHint('h264_nvenc')).not.toBe(codecHint('hevc_nvenc'));
    // "4x faster" was against prores_ks; ProRes now renders through
    // prores_aw (#1854), so no multiple is claimed.
    expect(codecHint('h264_nvenc')).not.toMatch(/\dx faster/);
  });

  it('points ProRes 422 users short of disk at LT', () => {
    expect(codecHint('prores_422')).toContain('ProRes LT');
  });

  it.each(['dnxhr', 'huffyuv'])("says VEGAS 21 can't open %s, and what to pick for it", (codec) => {
    expect(codecHint(codec)).toContain("VEGAS 21 can't open it");
    expect(codecHint(codec)).toContain(STRINGS.RENDER.CODEC_PRORES_422.split(' (')[0]);
  });

  it('has none for other codecs', () => {
    expect(codecHint('h264')).toBe('');
    expect(codecHint('custom')).toBe('');
    expect(codecHint(undefined)).toBe('');
  });
});

describe('startFinishCodecHints', () => {
  it('gives each Finish Clips picker its own hint line', () => {
    const els = {};
    for (const mode of ['obs', 'video', 'frames']) {
      els[`#config-finish-codec-${mode}`] = { value: 'hevc_nvenc', addEventListener: () => {} };
      els[`#config-finish-codec-${mode}-hint`] = { textContent: '', hidden: true };
    }
    globalThis.document = { querySelector: (sel) => els[sel] || null };
    try {
      startFinishCodecHints();
    } finally {
      delete globalThis.document;
    }
    for (const mode of ['obs', 'video', 'frames']) {
      const hint = els[`#config-finish-codec-${mode}-hint`];
      expect(hint.textContent).toBe(STRINGS.RENDER.CODEC_HINT_HEVC_NVENC);
      expect(hint.hidden).toBe(false);
    }
  });
});

describe('startCodecHint', () => {
  it('follows the select and hides when there is nothing to say', () => {
    const listeners = [];
    const select = { value: 'prores', addEventListener: (type, fn) => listeners.push([type, fn]) };
    const hint = { textContent: '', hidden: false };
    const change = (value) => {
      select.value = value;
      listeners.filter(([type]) => type === 'change').forEach(([, fn]) => fn());
    };

    startCodecHint(select, hint);
    expect(hint.textContent).toBe(STRINGS.RENDER.CODEC_HINT_PRORES);
    expect(hint.hidden).toBe(false);

    change('prores_lt');
    expect(hint.textContent).toBe(STRINGS.RENDER.CODEC_HINT_PRORES_LT);

    change('h264');
    expect(hint.hidden).toBe(true);
  });
});
