// finished_recording.js
// A batch recorded in HEVC (NVENC) (#1863): each take is the finished clip's
// picture, so all that is left is to add its sound, which the finish step does
// for every such batch. Free of the DOM and Tauri so it can be unit tested.

/** The Capture Codec that records the finished picture:
 *  `CaptureCodec::HevcNvenc` (native/src/patch/types.rs). */
const FINISHED_CODEC = 'hevc_nvenc';

/** What still needs a render: HLAE's layers turned on, or its sound turned
 *  off. The backend also reads the game's configs for these
 *  (`game_config::movie_layers`) and has the last word when a batch starts. */
const NEEDS_A_RENDER = /(?:^|;)\s*"?(?:mirv_movie_(?:separate_hud|splitstreams)"?\s+"?(?!0+(?:\.0*)?(?:["\s;]|$))[\d.]|mirv_movie_export_sound"?\s+"?0+(?:\.0*)?(?:["\s;]|$))/i;

/** Whether a batch set up like this records its clips finished. `commands`
 *  are the Initial and Scheduled Commands as typed. */
export function recordsFinished({ mode, codec, commands = [] }) {
  return mode === 'direct_to_video'
    && codec === FINISHED_CODEC
    && !commands.some((line) => NEEDS_A_RENDER.test(line));
}

/** Whether the takes that recorded these settings are finished pictures:
 *  `settings` is what the backend wrote beside them (`CaptureSettings`). */
export function wasRecordedFinished(settings) {
  return settings?.codec === FINISHED_CODEC;
}

/** What the finish step does with such a take, whatever its own codec is set
 *  to: Skip, which adds the sound and encodes nothing. */
export const ADD_SOUND_ONLY = { codec: 'source_copy', customArgs: '' };
