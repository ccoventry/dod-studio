// clip_takes_rows.js
// The words of each row of an open clip's takes and renders on the new look's Clips page,
// from capture_history_logic.js's lines, with no DOM (clip_takes_table.js draws them).

import { modeLabel } from './capture_history_logic.js';
import { withoutBrackets } from './clips_capture_words.js';
import { fileNameOf } from './path_display.js';
import { outcomeText } from './render_history.js';
import { isHudRender } from './take_renders.js';
import { dayTimeText } from './time_format.js';
import { STRINGS } from './strings.js';

const T = STRINGS.CLIP_TAKES;
const H = STRINGS.CAPTURE_HISTORY;

const isVideo = (render) => render.attempt.outcome === 'finished';

const madeWith = (what, fps) => [what, fps > 0 && T.fps(fps)].filter(Boolean).join(', ');

/** `3 takes, 2 videos`: a deleted take and a video that is gone count too, as both are listed. */
export function takesCount(lines) {
  const videos = lines.flatMap((line) => line.renders).filter(isVideo).length;
  return [T.takes(lines.length), videos && T.videos(videos)].filter(Boolean).join(', ');
}

/** What the take's Status says, `{ status, statusTitle }`: where its folder stands, else
 *  whether it was rendered: the HUD's own video is not the clip's. */
function takeStatus(line) {
  if (line.status === 'gone') return { status: T.TAKE_GONE, statusTitle: H.TAKE_GONE_TITLE };
  if (line.status === 'unknown') return { status: T.FOLDER_NOT_SAVED, statusTitle: H.TAKE_FOLDER_UNKNOWN_TITLE };
  if (line.status === 'checking') return { status: T.CHECKING };
  if (line.status === 'unchecked') return { status: T.NOT_CHECKED, statusTitle: H.CHECK_FAILED };
  return { status: line.renders.some((render) => isVideo(render) && !isHudRender(render.attempt)) ? T.RENDERED : T.NOT_RENDERED };
}

/** The row of one take; `folder` is null when there is none to open. */
export function takeRow(line, now) {
  const { capture_mode: mode, capture_fps: fps, captured_at: at } = line.record;
  return {
    name: line.takeName,
    notes: line.shared.length ? [{ text: H.sharedWith(line.shared), title: H.SHARED_TITLE }] : [],
    date: at ? dayTimeText(at, now) : T.NOT_SAVED,
    madeWith: madeWith(mode && withoutBrackets(modeLabel(mode)), fps) || T.NOT_SAVED,
    settings: `${line.capturedWith.text}\n${line.capturedWith.title}`,
    ...takeStatus(line),
    gone: line.status === 'gone',
    folder: line.status === 'exists' ? line.folder : null,
  };
}

/** What a render was made with: `ProRes 422, 120 fps`. */
function renderedWith({ codec, fps }, codecName) {
  return codec === 'source_copy' ? T.KEPT : madeWith(codecName(codec), fps);
}

/** The row of one render; `video` is null when there is none to show. `running`: it is
 *  the one its take is rendering now, which the history can't tell from one cut off. */
export function renderRow(render, { codecName, now, running = false }) {
  const { attempt, missing, sizeText } = render;
  const finished = isVideo(render);
  const notes = [
    attempt.custom_codec_args,
    finished && attempt.stops_short && STRINGS.RENDER.historyStopsShort(attempt.stops_short),
    !finished && attempt.error,
  ].filter(Boolean).map((text) => ({ text }));
  return {
    key: `${attempt.started_unix_ms}|${attempt.stream}`,
    name: finished ? fileNameOf(attempt.output_path) : T.NO_VIDEO,
    notes,
    date: dayTimeText(attempt.started_unix_ms, now),
    madeWith: renderedWith(attempt, codecName),
    status: finished ? (missing ? T.VIDEO_GONE : sizeText) : outcomeText(attempt, running ? attempt.started_unix_ms : null),
    problem: attempt.outcome === 'failed',
    gone: missing,
    video: render.videoPath,
  };
}
