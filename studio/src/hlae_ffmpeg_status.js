// hlae_ffmpeg_status.js
// What Configuration's "HLAE's FFmpeg" row says, from a `check_hlae_ffmpeg`
// reply and the capture settings. Pure, so a test can reach every case
// (#1571); config_wiring.js only writes the answer into the row.

import { STRINGS } from './strings.js';

const C = STRINGS.CAPTURE_CONFIG;

/** The fields the row reads: a change to any re-checks it. Half-Life is one
 *  because a relative `Path=` in the ini is resolved against hl.exe's folder
 *  (#1622). */
export const HLAE_FFMPEG_INPUTS = ['#hlae-path-input', '#ffmpeg-override-path-input', '#hl-path-input'];

/**
 * The ini that makes HLAE run a missing FFmpeg: HLAE reads it before its
 * bundled binary, so it is a problem whatever else is installed.
 * @returns {{ ini: string, target: string } | null}
 */
export function staleIni(result) {
  const s = result?.state;
  if (s?.state !== 'linked' || s.target_exists) return null;
  return { ini: s.ini, target: s.target };
}

/**
 * Whether the FFmpeg Override Path holds a path, by the backend's rule
 * (`hlae_ffmpeg_report::no_override`): blank and the bare default `ffmpeg`
 * both mean "use the one on PATH".
 * @param {string | undefined} value  the field's text
 */
export function overrideIsSet(value) {
  const v = (value || '').trim();
  return v !== '' && v.toLowerCase() !== 'ffmpeg';
}

/** The backend's reason a file isn't a working FFmpeg (`verify_is_ffmpeg`)
 *  names the file nearly always; when it doesn't, put `path` in front so the
 *  row still says which file was found on PATH. */
function namingTheFile(why, path) {
  return why.includes(path) ? why : `${path}: ${why}`;
}

/**
 * @param {object} result  the `check_hlae_ffmpeg` reply
 * @param {{ ffmpegCapture: boolean, agr: boolean, override?: string }} mode
 *   Video capture is ticked / AGR mode is selected / the FFmpeg Override
 *   Path's text
 * @returns {{ text: string, showLink: boolean } | null}  null: state unknown
 */
export function hlaeFfmpegStatus(result, { ffmpegCapture, agr, override }) {
  const s = result?.state || {};
  // Only a set override can be the wrong program. With none set, the problem
  // is the one on PATH: either there is none (the backend reports that as a
  // problem too), or the file found there doesn't work, and the backend's
  // reason says how.
  const problem = result?.app_ffmpeg_problem || null;
  const set = overrideIsSet(override);
  const badOverride = problem && set ? C.HLAE_FFMPEG_BAD_OVERRIDE(problem) : null;
  let appNote = null;
  if (problem && !set) {
    appNote = result?.app_ffmpeg
      ? C.HLAE_FFMPEG_APP_FFMPEG_BROKEN(namingTheFile(problem, result.app_ffmpeg))
      : C.HLAE_FFMPEG_NO_APP_FFMPEG;
  }
  // The button points HLAE at Render Studio's FFmpeg, and the backend checks
  // that one the same way before it writes (`hlae_ffmpeg::link`): with none,
  // or one that isn't FFmpeg, it could only fail.
  const showLink = !!result?.can_link && !problem;
  // Outranks every message below it, because it questions the thing they are
  // all about: if the hook DLL is not there, capture cannot work regardless of
  // what HLAE's ffmpeg folder contains. Still only a note — an unusual layout
  // should not stop someone who knows their install works.
  if (result?.missing_hook_dll) {
    return { text: C.HLAE_FFMPEG_NO_HOOK_DLL(result.missing_hook_dll), showLink };
  }
  // Next, because the "HLAE has no FFmpeg" lines below are wrong for it: HLAE
  // may well have one, and an ini it reads first points somewhere else. Name
  // the file so there is something to fix or delete.
  const stale = staleIni(result);
  if (stale) return { text: C.HLAE_FFMPEG_STALE(stale.ini, stale.target), showLink };

  // The toggle is on and HLAE has nothing to pipe to. Worth saying more
  // sharply than the generic "no FFmpeg" line below, because this is the
  // combination that produces a capture which runs to completion and records
  // no video at all.
  if (ffmpegCapture && !result?.usable) {
    return { text: C.FFMPEG_CAPTURE_UNAVAILABLE, showLink };
  }
  // AGR mode's sound goes through HLAE's FFmpeg too (#450).
  if (agr && !result?.usable) return { text: C.AGR_SOUND_UNAVAILABLE, showLink };

  switch (s.state) {
    case 'bundled':
      // HLAE's own binary says nothing about Render Studio's, which looks on
      // PATH with no override set. A set override that isn't FFmpeg has no
      // line here: BAD_OVERRIDE's "HLAE can't record" is untrue beside HLAE's
      // own binary.
      return { text: appNote ? `${C.HLAE_FFMPEG_BUNDLED(s.path)} ${appNote}` : C.HLAE_FFMPEG_BUNDLED(s.path), showLink };
    case 'linked':
      // If the override is not FFmpeg, saying the two "disagree" describes a
      // real difference and hides the actual problem, and the button would
      // only write the wrong program in.
      if (badOverride) return { text: badOverride, showLink };
      if (appNote) return { text: `${C.HLAE_FFMPEG_LINKED(s.target)} ${appNote}`, showLink };
      if (result.agrees_with_app === false && result.app_ffmpeg) {
        return { text: C.HLAE_FFMPEG_DIVERGED(s.target, result.app_ffmpeg), showLink };
      }
      return { text: C.HLAE_FFMPEG_LINKED(s.target), showLink };
    case 'missing':
      if (badOverride) return { text: badOverride, showLink };
      return { text: appNote ? `${C.HLAE_FFMPEG_MISSING} ${appNote}` : C.HLAE_FFMPEG_MISSING, showLink };
    default:
      return null;
  }
}
