import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { STRINGS } from './strings.js';

/** The Capture Codec picker's options on the page: value, catalog key and fallback text. */
function codecOptions() {
  const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
  const select = html.match(/<select id="config-capture-codec"[\s\S]*?<\/select>/);
  expect(select).not.toBeNull();
  return [...select[0].matchAll(/<option value="([^"]+)" data-str="CAPTURE_CONFIG\.([A-Z0-9_]+)">([^<]*)<\/option>/g)]
    .map(([, value, key, text]) => ({ value, key, text }));
}

describe('Capture Codec labels (#1681)', () => {
  it('each option on the page shows its catalog text before the strings load', () => {
    const options = codecOptions();
    expect(options.map((o) => o.value)).toEqual(['utvideo', 'hevc_nvenc', 'ffv1', 'x264_lossless', 'rawvideo']);
    for (const { key, text } of options) expect(text).toBe(STRINGS.CAPTURE_CONFIG[key]);
  });

  it('x264 lossless is labelled the slowest, not the smallest: it is about the size of FFV1', () => {
    expect(STRINGS.CAPTURE_CONFIG.CODEC_X264_LOSSLESS).toBe('x264 lossless (slowest)');
    expect(STRINGS.CAPTURE_CONFIG.CAPTURE_CODEC_TITLE).toContain('x264 lossless is about the size of FFV1');
    for (const { text } of codecOptions()) expect(text).not.toMatch(/smallest/i);
  });
});
