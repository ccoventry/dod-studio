import { describe, it, expect } from 'vitest';
import { hlaeFfmpegStatus, staleIni, HLAE_FFMPEG_INPUTS } from './hlae_ffmpeg_status.js';
import { STRINGS } from './strings.js';

const C = STRINGS.CAPTURE_CONFIG;
const INI = 'C:\\HLAE\\ffmpeg\\ffmpeg.ini';
const GONE = 'D:\\moved\\ffmpeg.exe';

// Somebody else's ini pointing at a moved FFmpeg, beside a bundled binary
// HLAE would not run (#1571).
const stale = {
  state: { state: 'linked', ini: INI, target: GONE, target_exists: false, ours: false },
  usable: false,
  can_link: false,
};

describe('HLAE FFmpeg row (#1571)', () => {
  it('names the stale ini in Video mode instead of saying HLAE has no FFmpeg', () => {
    const out = hlaeFfmpegStatus(stale, { ffmpegCapture: true, agr: false });
    expect(out.text).toBe(C.HLAE_FFMPEG_STALE(INI, GONE));
    expect(out.text).toContain(INI);
    expect(out.text).toContain(GONE);
    expect(out.showLink).toBe(false);
  });

  it('names it in AGR mode and with neither mode on', () => {
    for (const mode of [{ ffmpegCapture: false, agr: true }, { ffmpegCapture: false, agr: false }]) {
      expect(hlaeFfmpegStatus(stale, mode).text).toBe(C.HLAE_FFMPEG_STALE(INI, GONE));
    }
  });

  it('offers the link for a stale ini that is ours', () => {
    const ours = { ...stale, state: { ...stale.state, ours: true }, can_link: true };
    const out = hlaeFfmpegStatus(ours, { ffmpegCapture: true, agr: false });
    expect(out.text).toBe(C.HLAE_FFMPEG_STALE(INI, GONE));
    expect(out.showLink).toBe(true);
  });

  it('still says HLAE has no FFmpeg when there is none and nothing stale', () => {
    const missing = { state: { state: 'missing', folder: 'C:\\HLAE\\ffmpeg' }, usable: false, can_link: true };
    expect(hlaeFfmpegStatus(missing, { ffmpegCapture: true, agr: false }).text).toBe(C.FFMPEG_CAPTURE_UNAVAILABLE);
    expect(hlaeFfmpegStatus(missing, { ffmpegCapture: false, agr: true }).text).toBe(C.AGR_SOUND_UNAVAILABLE);
    expect(hlaeFfmpegStatus(missing, { ffmpegCapture: false, agr: false }).text).toBe(C.HLAE_FFMPEG_MISSING);
  });

  it('puts the hook DLL note ahead of a stale ini, and reports unknown states as null', () => {
    const out = hlaeFfmpegStatus({ ...stale, missing_hook_dll: 'C:\\HLAE\\AfxHookGoldSrc.dll' }, {});
    expect(out.text).toBe(C.HLAE_FFMPEG_NO_HOOK_DLL('C:\\HLAE\\AfxHookGoldSrc.dll'));
    expect(hlaeFfmpegStatus({ state: { state: 'no_install' } }, {})).toBeNull();
  });

  it('reads a working link as pointed-at', () => {
    const ok = { state: { state: 'linked', ini: INI, target: GONE, target_exists: true, ours: true }, usable: true, can_link: true, agrees_with_app: true };
    expect(hlaeFfmpegStatus(ok, { ffmpegCapture: true, agr: false }).text).toBe(C.HLAE_FFMPEG_LINKED(GONE));
    expect(staleIni(ok)).toBeNull();
  });
});

describe('the fields that re-check the row (#1622)', () => {
  it('include the Half-Life path, which a relative ini path is resolved against', () => {
    expect(HLAE_FFMPEG_INPUTS).toContain('#hl-path-input');
  });
});
