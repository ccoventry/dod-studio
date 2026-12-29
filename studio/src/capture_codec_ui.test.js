import { describe, it, expect, vi } from 'vitest';
import { clearCodecNotice, startCodecNotice } from './capture_codec_ui.js';

describe('the notice that a batch records in Ut Video after all (#1863)', () => {
  it('is about one batch: the next one takes it down, whatever it records in', () => {
    let hear;
    const up = [];
    const toast = vi.fn((text) => {
      const shown = { text, remove: () => up.splice(up.indexOf(shown), 1) };
      up.push(shown);
      return shown;
    });
    startCodecNotice({ listen: async (_event, heard) => { hear = heard; }, toast });
    hear({ payload: 'separate HUD needs a render' });
    hear({ payload: 'splitstream needs a render' });
    expect(up.map(({ text }) => text)).toEqual(['splitstream needs a render']);
    clearCodecNotice();
    expect(up).toEqual([]);
    clearCodecNotice();
  });
});
