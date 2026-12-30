//! Tests of `picture_filter`: which steps a render gets, in order.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};

use super::*;
use crate::hlcr::config::{RenderCodec, RenderColours, RenderConfig};
use crate::hlcr::scanner::{ClipData, ClipType};

/// The filter of a render of a BMP take, for which FFmpeg is asked nothing.
async fn chain(clip_type: ClipType, codec: RenderCodec, colours: RenderColours) -> Option<String> {
    let clip = ClipData {
        clip_name: None,
        take_folder: "take0000".to_string(),
        clip_type,
        img_folder: "all".to_string(),
        wav_file: Some("sound.wav".to_string()),
        base_name: "t".to_string(),
        frame_count: 10,
        width: 0,
        height: 0,
        date: "-".to_string(),
        video_file: None,
        alpha_folder: None,
        partial: None,
        has_no_sound: false,
    };
    let config = RenderConfig {
        target_codec: codec,
        colours,
        ..RenderConfig::default()
    };
    let (tx, _rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let job = RenderJob::new("1".to_string(), clip, config, tx, cancel);
    let Ok(chain) = for_job(&job).await else {
        panic!("nothing gave the question up");
    };
    chain
}

/// The old choice's command lines stay exactly as they were, so a render
/// stopped in an older Studio still resumes.
#[tokio::test]
async fn the_old_colours_add_no_step() {
    for clip_type in [ClipType::Single, ClipType::HudOnly] {
        let chain = chain(clip_type, RenderCodec::ProRes422, RenderColours::Untagged);
        assert_eq!(chain.await, None);
    }
}

#[tokio::test]
async fn each_render_gets_its_own_steps() {
    let bt709 = RenderColours::Bt709;
    let prores = chain(ClipType::Single, RenderCodec::ProRes422, bt709).await;
    assert!(prores.unwrap().starts_with("scale=out_color_matrix=bt709:"));
    let rgb = chain(ClipType::Single, RenderCodec::UncompressedRgb, bt709).await;
    assert_eq!(rgb.as_deref(), Some("vflip"));
    let rgb_hud = chain(ClipType::HudOnly, RenderCodec::UncompressedRgb, bt709).await;
    assert!(rgb_hud.unwrap().starts_with("scale="));
    let custom = chain(ClipType::Single, RenderCodec::Custom, bt709).await;
    assert_eq!(custom, None);
}
