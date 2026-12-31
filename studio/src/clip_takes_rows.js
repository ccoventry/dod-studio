// clip_takes_rows.js
// The words of each row of an open clip's takes and renders on the new look's Clips page,
// from capture_history_logic.js's lines, with no DOM (clip_takes_table.js draws them).

import { modeLabel } from './capture_history_logic.js';
import { CLIP_ACTION } from './clip_view.js';
import { withoutBrackets } from './clips_capture_words.js';
import { fileNameOf } from './path_display.js';
import { outcomeText } from './render_history.js';
import { isHudRender } from './take_renders.js';
import { dayTimeText } from './time_format.js';
import { STRINGS } from './strings.js';

const T = STRINGS.CLIP_TAKES;
const H = STRINGS.CAPTURE_HISTORY;
const S = STRINGS.CLIPS_PAGE;

const isVideo = (render) => render.attempt.outcome === 'finished';

/** Whether a take has a video of its own: the HUD's is not the clip's. */
const isRendered = (line) => line.renders.some((render) => isVideo(render) && !isHudRender(render.attempt));

const madeWith = (what, fps, size) => [what, size, fps > 0 && T.fps(fps)].filter(Boolean).join(', ');

/** The picture's size, where the take kept it. */
const sizeOf = ({ settings }) => settings?.width > 0 && settings.height > 0 && H.size(settings.width, settings.height);

/** A clip's `lines`, the newest first, as `{ main, folded }`: the newest take that is on the
 *  disk, or the newest while none is, and the others, which fold into one line. One the
 *  disk wasn't asked about yet, just captured, holds its place until it was. */
export function foldTakes(lines) {
  const main = lines.find(({ status }) => status === 'exists' || status === 'checking') ?? lines[0];
  return { main, folded: lines.filter((line) => line !== main) };
}

/** What the line of the folded takes says, `bytes` being what those on the disk take up
 *  together, null while that isn't known. `lines` are all of the clip's. */
export function foldedWords(lines, bytes, formatSize) {
  const { main, folded } = foldTakes(lines);
  const gone = folded.every((line) => line.status === 'gone');
  const size = gone ? T.foldedGone(folded.length) : bytes != null && formatSize(bytes);
  return T.foldedTakes(folded.length, lines[0] !== main, size);
}

/** What the take's Status says, `{ status, statusTitle }`: where its folder stands, else
 *  whether it was rendered. */
function takeStatus(line) {
  if (line.status === 'gone') return { status: T.TAKE_GONE, statusTitle: H.TAKE_GONE_TITLE };
  if (line.status === 'unknown') return { status: T.FOLDER_NOT_SAVED, statusTitle: H.TAKE_FOLDER_UNKNOWN_TITLE };
  if (line.status === 'checking') return { status: T.CHECKING };
  if (line.status === 'unchecked') return { status: T.NOT_CHECKED, statusTitle: H.CHECK_FAILED };
  return { status: isRendered(line) ? T.RENDERED : T.NOT_RENDERED };
}

/** The row of one take; `folder` is null when there is none to open. */
export function takeRow(line, now) {
  const { capture_mode: mode, capture_fps: fps } = line.record;
  const { capturedAt: at } = line;
  return {
    name: line.takeName,
    notes: line.shared.length ? [{ text: H.sharedWith(line.shared), title: H.SHARED_TITLE }] : [],
    date: at ? dayTimeText(at, now) : T.NOT_SAVED,
    madeWith: madeWith(mode && withoutBrackets(modeLabel(mode)), fps, sizeOf(line.record)) || T.NOT_SAVED,
    settings: `${line.capturedWith.text}\n${line.capturedWith.title}`,
    gone: line.status === 'gone',
    folder: line.status === 'exists' ? line.folder : null,
  };
}

/**
 * What the take's Status and its button say, given `work`, what its renders are doing
 * (clips_page_logic.js's renderState(), or `starting`), or null: `{ status, statusTitle,
 * problem, action }`, `action` as a clip's row has it (clip_view.js), null for a take that
 * can't be rendered here.
 */
export function takeWork(line, work) {
  const standing = { ...takeStatus(line), problem: false };
  if (line.status !== 'exists' || line.record.capture_mode === 'agr') return { ...standing, action: null };
  const again = isRendered(line) || work?.kind === 'failed';
  const action = { id: CLIP_ACTION.RENDER, label: again ? S.RENDER_AGAIN : S.RENDER, title: isRendered(line) ? T.RENDER_AGAIN_TITLE : '' };
  const cancel = { id: CLIP_ACTION.CANCEL, label: S.CANCEL_RENDER, title: '' };
  return {
    starting: { status: S.STARTING, problem: false, action: { ...action, off: true } },
    rendering: { status: S.rendering(work?.percent), problem: false, action: cancel },
    queued: { status: S.WAITING, problem: false, action: cancel },
    failed: { status: S.RENDER_FAILED, problem: true, action },
  }[work?.kind] ?? { ...standing, action };
}

/** What a render was made with: `ProRes 422, 120 fps`. */
function renderedWith({ codec, fps }, codecName) {
  return codec === 'source_copy' ? T.KEPT : madeWith(codecName(codec), fps);
}

/** The row of one render; `video` is null when there is none to show. `running`: it
 *  runs now, which its history can't tell from one that was cut off. */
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
