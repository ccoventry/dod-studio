// finished_recording.js
// A batch recorded in HEVC (NVENC) (#1863): each take is the finished clip's
// picture, so all that is left is to add its sound, which the finish step does
// for every such batch. Free of the DOM and Tauri so it can be unit tested.

/** The Capture Codec that records the finished picture:
 *  `CaptureCodec::HevcNvenc` (native/src/patch/types.rs). */
const FINISHED_CODEC = 'hevc_nvenc';

/** HLAE's sound beside the picture. */
const SOUND = 'mirv_movie_export_sound';

/** What still needs a render when a command turns it on, or the sound off:
 *  `WATCHED` in the backend's `game_config::movie_layers`, which also reads
 *  the game's configs and has the last word when a batch starts. */
const WATCHED = ['mirv_movie_separate_hud', 'mirv_movie_splitstreams', 'mirv_movie_depthdump', 'mirv_movie_stereomode', SOUND];

/** One word of a console line: quoted, or up to a blank. `;` ends a command,
 *  one that `//` turned into a comment too: the console splits at it first. */
const WORD = /"([^"]*)"?|;|\/\/[^;]*|[^\s";]+/g;

/** The commands of a typed console line, each as its words. */
function commandsOf(line) {
  const commands = [[]];
  for (const [text, quoted] of String(line).matchAll(WORD)) {
    if (quoted !== undefined) commands.at(-1).push(quoted);
    else if (text === ';') commands.push([]);
    else if (!text.startsWith('//')) commands.at(-1).push(text);
  }
  return commands;
}

function needsARender([name, value]) {
  const watched = String(name).toLowerCase();
  const number = parseFloat(value);
  if (!WATCHED.includes(watched) || Number.isNaN(number)) return false;
  return (number !== 0) !== (watched === SOUND);
}

/** Whether a batch set up like this records its clips finished. `commands`
 *  are the Initial and Scheduled Commands as typed. */
export function recordsFinished({ mode, codec, commands = [] }) {
  return mode === 'direct_to_video'
    && codec === FINISHED_CODEC
    && !commands.some((line) => commandsOf(line).some(needsARender));
}

/** Whether the takes that recorded these settings are finished pictures:
 *  `settings` is what the backend wrote beside them (`CaptureSettings`). */
export function wasRecordedFinished(settings) {
  return settings?.codec === FINISHED_CODEC;
}
