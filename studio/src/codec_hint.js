// codec_hint.js
// The line under Render Settings' Codec picker that says what the selected
// choice is for, so picking between sizes of the same codec isn't a guess, and
// which ones VEGAS 21 can't open (docs/intermediate_codec_comparison.md).
// Software H.264 and Custom have no line.
import { STRINGS } from './strings.js';

const HINT_KEYS = {
  prores: 'CODEC_HINT_PRORES',
  prores_422: 'CODEC_HINT_PRORES_422',
  prores_lt: 'CODEC_HINT_PRORES_LT',
  prores_4444: 'CODEC_HINT_PRORES_4444',
  uncompressed: 'CODEC_HINT_UNCOMPRESSED',
  uncompressed_rgb: 'CODEC_HINT_UNCOMPRESSED_RGB',
  h264_nvenc: 'CODEC_HINT_H264_NVENC',
  hevc_nvenc: 'CODEC_HINT_HEVC_NVENC',
  dnxhr: 'CODEC_HINT_DNXHR',
  huffyuv: 'CODEC_HINT_HUFFYUV',
};

/** The hint for a `RenderCodec` string id, or '' when it has none. */
export function codecHint(codec) {
  const key = HINT_KEYS[codec];
  return key ? STRINGS.RENDER[key] : '';
}

/** Keeps `hint` showing the hint for `select`'s value, hidden when empty. */
export function startCodecHint(select, hint) {
  if (!select || !hint) return;
  const sync = () => {
    const text = codecHint(select.value);
    hint.textContent = text;
    hint.hidden = !text;
  };
  select.addEventListener('change', sync);
  sync();
}

/** The same hint under each Finish Clips codec picker (#1853). */
export function startFinishCodecHints() {
  for (const mode of ['obs', 'video', 'frames']) {
    startCodecHint(
      document.querySelector(`#config-finish-codec-${mode}`),
      document.querySelector(`#config-finish-codec-${mode}-hint`),
    );
  }
}
