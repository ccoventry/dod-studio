//! The colours a render writes when its codec stores YUV (#2128).
//!
//! FFmpeg turns RGB into YUV with the BT.601 matrix and writes no tag to say
//! so. VEGAS reads HD video as BT.709, tagged or not, so saturated colours of
//! such a clip shift: 75% green by 28 levels (#1862,
//! `docs/intermediate_codec_comparison.md`). [`BT709`] converts with the
//! BT.709 matrix instead and tags the frames, which players read.

use crate::hlcr::config::{RenderCodec, RenderColours, RenderConfig};
use crate::hlcr::scanner::{ClipData, ClipType, clip_is_skip_eligible};

/// The conversion and its four tags. `scale` does the conversion itself, into
/// the encoder's pixel format, where FFmpeg would otherwise add one of its
/// own. `setparams` tags the frames: given as output options,
/// `-color_primaries` and `-color_trc` don't reach the file. A combine that has
/// a BT.709 clip takes it too.
pub(crate) const BT709: &str = "scale=out_color_matrix=bt709:out_range=tv,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv";

/// The comment that says a render's AVI is BT.709. An AVI has no field for
/// colours, so Combine Clips would take it for one in the old colours.
pub(crate) const AVI_MARK: &str = "BT.709 colours";

/// The filter that gives a render of `config` its colours: the last step on
/// its picture before the encoder, after the HUD pass's merge too. `None` for
/// the old output, which stays FFmpeg's own, and for a render the choice
/// doesn't reach ([`applies_to`]).
pub(super) fn filter_for(is_hud: bool, config: &RenderConfig) -> Option<&'static str> {
    (applies_to(is_hud, config.target_codec) && config.colours == RenderColours::Bt709)
        .then_some(BT709)
}

/// The comment for a render of `clip` that goes into an AVI, `None` for one
/// whose picture isn't BT.709 YUV. An OBS take's (its own sound in its video)
/// is with either choice: Studio has OBS record BT.709, and FFmpeg changes no
/// numbers from YUV to YUV.
pub(super) fn avi_mark(clip: &ClipData, config: &RenderConfig) -> Option<&'static str> {
    let is_hud = clip.clip_type == ClipType::HudOnly;
    let bt709 = config.colours == RenderColours::Bt709 || clip_is_skip_eligible(clip);
    (applies_to(is_hud, config.target_codec) && bt709).then_some(AVI_MARK)
}

/// Whether the Colours choice changes what this render writes: not for RGB,
/// which has no matrix, nor for Custom, whose arguments are the user's, nor
/// for Skip. The HUD pass is ProRes 4444 whatever the codec.
pub(super) fn applies_to(is_hud: bool, codec: RenderCodec) -> bool {
    is_hud
        || !matches!(
            codec,
            RenderCodec::UncompressedRgb | RenderCodec::Custom | RenderCodec::SourceCopy
        )
}

#[cfg(test)]
#[path = "colour_matrix_tests.rs"]
mod tests;
