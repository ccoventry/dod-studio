import { describe, it, expect } from 'vitest';
import { hlaeFfmpegStatus, staleIni, overrideIsSet, HLAE_FFMPEG_INPUTS } from './hlae_ffmpeg_status.js';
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

describe('an FFmpeg Override Path that is empty is not blamed', () => {
  // What the backend says when the override is empty and PATH has no FFmpeg
  // (native/src/messages.rs NO_FFMPEG_ON_PATH).
  const NONE_ON_PATH = 'no ffmpeg.exe was found on PATH, and no override is set';
  const TARGET = 'C:\\tools\\ffmpeg.exe';
  const linkedOk = {
    state: { state: 'linked', ini: INI, target: TARGET, target_exists: true, ours: true },
    usable: true,
    can_link: true,
    app_ffmpeg: null,
    agrees_with_app: null,
    app_ffmpeg_problem: NONE_ON_PATH,
  };
  const missing = {
    state: { state: 'missing', folder: 'C:\\HLAE\\ffmpeg' },
    usable: false,
    can_link: true,
    app_ffmpeg_problem: NONE_ON_PATH,
  };
  const off = { ffmpegCapture: false, agr: false };

  it('says HLAE is pointed at its FFmpeg and Render Studio has none, when nothing is set', () => {
    for (const override of ['', 'ffmpeg', '  FFmpeg ', undefined]) {
      const out = hlaeFfmpegStatus(linkedOk, { ffmpegCapture: true, agr: false, override });
      expect(out.text).toBe(`${C.HLAE_FFMPEG_LINKED(TARGET)} ${C.HLAE_FFMPEG_NO_APP_FFMPEG}`);
      expect(out.text).not.toContain("isn't FFmpeg");
      // A field reading the bare default `ffmpeg` isn't empty.
      expect(out.text).not.toContain('is empty');
    }
  });

  it('names the broken FFmpeg found on PATH and why, rather than saying none was found', () => {
    // An `ffmpeg` on PATH that fails `verify_is_ffmpeg`: the backend gives its
    // path and the reason, which names it (messages.rs did_not_respond_to_version_flag).
    const SHIM = 'C:\\shims\\ffmpeg.exe';
    const why = `${SHIM} did not respond to -version`;
    const linkedBroken = { ...linkedOk, app_ffmpeg: SHIM, agrees_with_app: false, app_ffmpeg_problem: why };
    const missingBroken = { ...missing, app_ffmpeg: SHIM, app_ffmpeg_problem: why };
    for (const override of ['', 'ffmpeg']) {
      const linked = hlaeFfmpegStatus(linkedBroken, { ...off, override }).text;
      expect(linked).toBe(`${C.HLAE_FFMPEG_LINKED(TARGET)} ${C.HLAE_FFMPEG_APP_FFMPEG_BROKEN(why)}`);
      const none = hlaeFfmpegStatus(missingBroken, { ...off, override }).text;
      expect(none).toBe(`${C.HLAE_FFMPEG_MISSING} ${C.HLAE_FFMPEG_APP_FFMPEG_BROKEN(why)}`);
      for (const text of [linked, none]) {
        expect(text).toContain(why);
        expect(text).toContain('found on PATH');
        expect(text).not.toContain('none was found');
        expect(text).not.toContain("isn't FFmpeg");
      }
    }
  });

  it('puts the PATH file in front of a reason that does not name it', () => {
    const SHIM = 'C:\\shims\\ffmpeg.exe';
    const reply = { ...linkedOk, app_ffmpeg: SHIM, app_ffmpeg_problem: 'Access is denied. (os error 5)' };
    expect(hlaeFfmpegStatus(reply, { ...off, override: '' }).text).toBe(
      `${C.HLAE_FFMPEG_LINKED(TARGET)} ${C.HLAE_FFMPEG_APP_FFMPEG_BROKEN(`${SHIM}: Access is denied. (os error 5)`)}`,
    );
  });

  it('says neither has one when HLAE has none either', () => {
    const out = hlaeFfmpegStatus(missing, { ...off, override: 'ffmpeg' });
    expect(out.text).toBe(`${C.HLAE_FFMPEG_MISSING} ${C.HLAE_FFMPEG_NO_APP_FFMPEG}`);
    // Also shown with the bare default ffmpeg in the box: something is set there.
    expect(out.text).not.toMatch(/no FFmpeg Override Path/i);
    expect(out.text).not.toContain("isn't FFmpeg");
  });

  it('still blames an override that is set and is not FFmpeg', () => {
    const why = 'ffplay.exe isn\'t ffmpeg.exe';
    const bad = { ...linkedOk, app_ffmpeg_problem: why };
    expect(hlaeFfmpegStatus(bad, { ...off, override: 'C:\\tools\\ffplay.exe' }).text)
      .toBe(C.HLAE_FFMPEG_BAD_OVERRIDE(why));
    expect(hlaeFfmpegStatus({ ...missing, app_ffmpeg_problem: why }, { ...off, override: 'ffmpeg.exe' }).text)
      .toBe(C.HLAE_FFMPEG_BAD_OVERRIDE(why));
  });

  it('says to pick ffmpeg.exe once when the reason already ends with it', () => {
    // messages.rs, not_named_ffmpeg.
    const why = "HLAE.exe isn't ffmpeg.exe, so it wasn't started to check it. Pick ffmpeg.exe";
    const { text } = hlaeFfmpegStatus({ ...missing, app_ffmpeg_problem: why }, { ...off, override: 'C:\\HLAE\\HLAE.exe' });
    expect(text.match(/Pick ffmpeg\.exe/g)).toHaveLength(1);
    expect(text).toContain('HLAE can only record with ffmpeg.exe.');
  });

  // Part of #2273: HLAE's own binary hid that Render Studio has none.
  it('says Render Studio has none, or names the broken one on PATH, beside a bundled FFmpeg', () => {
    const BUNDLED = 'C:\\HLAE\\ffmpeg\\bin\\ffmpeg.exe';
    const bundled = { state: { state: 'bundled', path: BUNDLED }, usable: true, can_link: false, app_ffmpeg_problem: NONE_ON_PATH };
    for (const override of ['', 'ffmpeg']) {
      expect(hlaeFfmpegStatus(bundled, { ...off, override }).text)
        .toBe(`${C.HLAE_FFMPEG_BUNDLED(BUNDLED)} ${C.HLAE_FFMPEG_NO_APP_FFMPEG}`);
    }
    const SHIM = 'C:\\shims\\ffmpeg.exe';
    const why = `${SHIM} did not respond to -version`;
    expect(hlaeFfmpegStatus({ ...bundled, app_ffmpeg: SHIM, app_ffmpeg_problem: why }, { ...off, override: '' }).text)
      .toBe(`${C.HLAE_FFMPEG_BUNDLED(BUNDLED)} ${C.HLAE_FFMPEG_APP_FFMPEG_BROKEN(why)}`);
    expect(hlaeFfmpegStatus({ ...bundled, app_ffmpeg_problem: null }, { ...off, override: '' }).text)
      .toBe(C.HLAE_FFMPEG_BUNDLED(BUNDLED));
  });

  // Part of #2273: the button points HLAE at Render Studio's FFmpeg, so with
  // none, or one that isn't FFmpeg, it could only fail.
  it('hides Point HLAE at FFmpeg while Render Studio has no working FFmpeg', () => {
    expect(hlaeFfmpegStatus(missing, { ...off, override: '' }).showLink).toBe(false);
    expect(hlaeFfmpegStatus(linkedOk, { ...off, override: 'ffmpeg' }).showLink).toBe(false);
    expect(hlaeFfmpegStatus({ ...missing, app_ffmpeg_problem: 'ffplay.exe isn\'t ffmpeg.exe' }, { ...off, override: 'C:\\tools\\ffplay.exe' }).showLink).toBe(false);
    // Hidden under the sharper capture line too.
    expect(hlaeFfmpegStatus(missing, { ffmpegCapture: true, agr: false, override: '' }).showLink).toBe(false);
    expect(hlaeFfmpegStatus({ ...missing, app_ffmpeg: TARGET, app_ffmpeg_problem: null }, { ...off, override: '' }).showLink).toBe(true);
  });

  it('reads blank and the bare default as unset, like the backend', () => {
    expect(['', '  ', 'ffmpeg', 'FFMPEG', undefined].map(overrideIsSet)).toEqual([false, false, false, false, false]);
    expect(overrideIsSet('ffmpeg.exe')).toBe(true);
    expect(overrideIsSet('D:\\tools\\ffmpeg.exe')).toBe(true);
  });
});

describe('the fields that re-check the row (#1622)', () => {
  it('include the Half-Life path, which a relative ini path is resolved against', () => {
    expect(HLAE_FFMPEG_INPUTS).toContain('#hl-path-input');
  });
});
