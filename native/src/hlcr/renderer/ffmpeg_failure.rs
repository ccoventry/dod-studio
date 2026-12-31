//! The text a failed FFmpeg render shows: its exit code and log, led by a
//! plain line when the log, or the clip's size, says why in words a user can
//! act on.

use crate::hlcr::config::RenderCodec;
use crate::hlcr::scanner::ClipData;

/// What FFmpeg's log says when the card has no free NVENC session: too many
/// NVENC encodes at once (Max Concurrent Renders, OBS or another program).
/// The driver reports `incompatible client key (21)` (current drivers) or
/// `out of memory (10)` (older ones) for that call; the same log then also
/// prints `No capable devices found`, so this is checked first (#1853).
const NVENC_SESSIONS_FULL: &[&str] = &[
    "OpenEncodeSessionEx failed: incompatible client key",
    "OpenEncodeSessionEx failed: out of memory",
];

/// What FFmpeg's log says when an NVENC encoder cannot start on this PC: no
/// NVIDIA card or driver (`nvcuda.dll`, `CUDA_ERROR_NO_DEVICE`,
/// `nvEncodeAPI`). FFmpeg's last lines then blame the bitrate or frame size
/// ("maybe incorrect parameters"), which points the wrong way (#1853).
const NVENC_UNAVAILABLE: &[&str] = &[
    "Cannot load nvcuda.dll",
    "CUDA_ERROR_NO_DEVICE",
    "Cannot load nvEncodeAPI",
];

/// What FFmpeg's log says when the card's encoder refuses this clip with
/// this codec: a card without the codec, a frame too big for it (H.264
/// NVENC stops at 4096 wide; a 5120x2880 clip prints only this line), or
/// any other session the driver refuses.
const NVENC_CANNOT_ENCODE: &[&str] = &["No capable devices found", "OpenEncodeSessionEx failed"];

/// What a failed render was making.
pub(super) struct Picture {
    codec: RenderCodec,
    width: u32,
    height: u32,
}

impl Picture {
    /// `clip` in the codec picked for it.
    pub(super) fn of(clip: &ClipData, codec: RenderCodec) -> Self {
        Self {
            codec,
            width: clip.width,
            height: clip.height,
        }
    }

    /// Whether the codec's encoder refuses every picture of this size, odd one
    /// way or the other. From the size, not the log: the encoders word it
    /// differently. libx264 stores one colour sample for two pixels each way,
    /// and `prores_aw` (4444 too) and HuffYUV take no odd width. DNxHR and the
    /// uncompressed choices store an odd picture. NVENC, Custom and Skip are
    /// not judged by size: what they refuse isn't known here.
    fn has_an_odd_side_the_codec_refuses(&self) -> bool {
        let odd_width = !self.width.is_multiple_of(2);
        match self.codec {
            RenderCodec::H264Software => odd_width || !self.height.is_multiple_of(2),
            RenderCodec::ProRes
            | RenderCodec::ProRes422
            | RenderCodec::ProResLt
            | RenderCodec::ProRes4444
            | RenderCodec::HuffYuv => odd_width,
            RenderCodec::DnxHr
            | RenderCodec::Uncompressed
            | RenderCodec::UncompressedRgb
            | RenderCodec::NvencH264
            | RenderCodec::NvencHevc
            | RenderCodec::Custom
            | RenderCodec::SourceCopy => false,
        }
    }
}

/// A failed render's text: [`crate::messages::render::ffmpeg_failed`], led
/// by a line saying what to change when the log says why an NVENC encoder
/// could not start, or when the codec can't store a picture this size. The
/// choice stays offered: the line only says what to pick or change instead.
/// `picture` is `None` for a HUD pass, whose own codec takes any size.
pub(super) fn failure_text(exit_code: &str, log: &str, picture: Option<&Picture>) -> String {
    let failed = crate::messages::render::ffmpeg_failed(exit_code, log);
    let has = |signs: &[&str]| signs.iter().any(|sign| log.contains(sign));
    let lead = if has(NVENC_SESSIONS_FULL) {
        crate::messages::render::nvenc_sessions_full()
    } else if has(NVENC_UNAVAILABLE) {
        crate::messages::render::nvenc_unavailable()
    } else if has(NVENC_CANNOT_ENCODE) {
        crate::messages::render::nvenc_cannot_encode()
    } else if let Some(picture) = picture.filter(|p| p.has_an_odd_side_the_codec_refuses()) {
        crate::messages::render::codec_needs_even_size(
            picture.codec.label(),
            picture.width,
            picture.height,
        )
    } else {
        return failed;
    };
    format!("{lead} {failed}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::render::{nvenc_cannot_encode, nvenc_sessions_full, nvenc_unavailable};

    /// FFmpeg 7.1.1's log for `hevc_nvenc` with no usable card
    /// (`CUDA_VISIBLE_DEVICES=99`, an RTX 3070 Ti hidden from it).
    const NO_DEVICE_LOG: &str = "[hevc_nvenc @ 000001] cuInit(0) failed -> CUDA_ERROR_NO_DEVICE: no CUDA-capable device is detected
[vost#0:0/hevc_nvenc @ 000002] Error while opening encoder - maybe incorrect parameters such as bit_rate, rate, width or height.
[out#0/mp4 @ 000003] Nothing was written into output file, because at least one of its streams received no packets.";

    /// FFmpeg 7.1.1's log for the 13th of 14 `hevc_nvenc` encodes started at
    /// once on an RTX 3070 Ti (exit 127): the card's session table is full.
    const SESSIONS_FULL_LOG: &str = "[hevc_nvenc @ 000001] OpenEncodeSessionEx failed: incompatible client key (21): (no details)
[hevc_nvenc @ 000001] No capable devices found
[vost#0:0/hevc_nvenc @ 000002] Error while opening encoder - maybe incorrect parameters such as bit_rate, rate, width or height.";

    /// FFmpeg 7.1.1's log for `h264_nvenc` on a 5120x2880 clip, wider than
    /// H.264 NVENC encodes, on an RTX 3070 Ti that renders it in HEVC.
    const TOO_BIG_LOG: &str = "[h264_nvenc @ 000001] No capable devices found
[vost#0:0/h264_nvenc @ 000002] Error while opening encoder - maybe incorrect parameters such as bit_rate, rate, width or height.";

    fn assert_led_by(lead: &str, log: &str) {
        let text = failure_text("171", log, None);
        assert!(text.starts_with(lead), "{text}");
        assert!(text.contains("exit code: 171"), "{text}");
        assert!(text.contains(log), "{text}");
    }

    #[test]
    fn an_nvenc_encoder_that_cannot_start_leads_with_what_to_pick() {
        for log in [
            NO_DEVICE_LOG,
            "[h264_nvenc @ 0] Cannot load nvcuda.dll",
            "[hevc_nvenc @ 0] Cannot load nvEncodeAPI64.dll",
        ] {
            assert_led_by(&nvenc_unavailable(), log);
        }
    }

    #[test]
    fn a_full_nvenc_session_table_says_to_lower_concurrent_renders() {
        for log in [
            SESSIONS_FULL_LOG,
            "[h264_nvenc @ 0] OpenEncodeSessionEx failed: out of memory (10): (no details)\n[h264_nvenc @ 0] No capable devices found",
        ] {
            assert_led_by(&nvenc_sessions_full(), log);
            assert!(!failure_text("127", log, None).contains(&nvenc_unavailable()));
        }
        assert!(nvenc_sessions_full().contains("Max Concurrent Renders"));
    }

    #[test]
    fn no_capable_devices_does_not_claim_there_is_no_card() {
        for log in [
            TOO_BIG_LOG,
            "[hevc_nvenc @ 0] OpenEncodeSessionEx failed: unsupported device (2): (no details)",
        ] {
            assert_led_by(&nvenc_cannot_encode(), log);
            assert!(!failure_text("171", log, None).contains(&nvenc_unavailable()));
        }
        assert!(nvenc_cannot_encode().contains("too big"));
    }

    #[test]
    fn any_other_failure_is_the_exit_code_and_log_alone() {
        let log = "[vost#0:0/prores_aw @ 0] Error while opening encoder - maybe incorrect parameters such as bit_rate, rate, width or height.";
        assert_eq!(
            failure_text("1", log, None),
            crate::messages::render::ffmpeg_failed("1", log)
        );
    }

    /// The sizes and codecs FFmpeg 6.1 was seen to refuse, and to render, in a
    /// clip 1281 wide and one 721 high.
    #[test]
    fn an_odd_size_the_codec_cant_store_leads_with_what_to_pick() {
        let log = "[prores_aw @ 0] frame width needs to be multiple of 2";
        let failed = |codec, width, height| {
            let picture = Picture {
                codec,
                width,
                height,
            };
            failure_text("234", log, Some(&picture))
        };
        let plain = failure_text("234", log, None);
        use RenderCodec::*;
        for codec in [
            H264Software,
            ProRes,
            ProRes422,
            ProResLt,
            ProRes4444,
            HuffYuv,
        ] {
            let text = failed(codec, 1281, 720);
            assert!(text.starts_with("This take is 1281x720, "), "{text}");
            assert!(text.contains(codec.label()), "{text}");
            // A retry keeps the row's codec, so it can't be what to do.
            assert!(text.contains("Scan for Takes"), "{text}");
            // The one VEGAS opens comes first; the other is named with its catch.
            assert!(text.contains("pick Uncompressed RGB"), "{text}");
            assert!(
                text.contains("DNxHR HQ takes this size too, but VEGAS 21 can't open it."),
                "{text}"
            );
            assert!(text.ends_with(&plain), "{text}");
            assert_eq!(failed(codec, 1280, 720), plain, "{codec:?}");
            assert_eq!(
                failed(codec, 1280, 721) != plain,
                codec == H264Software,
                "{codec:?}"
            );
        }
        for codec in [DnxHr, Uncompressed, UncompressedRgb, Custom] {
            assert_eq!(failed(codec, 1281, 721), plain, "{codec:?}");
        }
    }
}
