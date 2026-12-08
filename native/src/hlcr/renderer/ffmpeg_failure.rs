//! The text a failed FFmpeg render shows: its exit code and log, led by a
//! plain line when the log says why in words a user can act on.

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

/// A failed render's text: [`crate::messages::render::ffmpeg_failed`], led
/// by a line saying what to change when the log says why an NVENC encoder
/// could not start. The choice stays offered: the line only says what to
/// pick or change instead.
pub(super) fn failure_text(exit_code: &str, log: &str) -> String {
    let failed = crate::messages::render::ffmpeg_failed(exit_code, log);
    let has = |signs: &[&str]| signs.iter().any(|sign| log.contains(sign));
    let lead = if has(NVENC_SESSIONS_FULL) {
        crate::messages::render::nvenc_sessions_full()
    } else if has(NVENC_UNAVAILABLE) {
        crate::messages::render::nvenc_unavailable()
    } else if has(NVENC_CANNOT_ENCODE) {
        crate::messages::render::nvenc_cannot_encode()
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
        let text = failure_text("171", log);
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
            assert!(!failure_text("127", log).contains(&nvenc_unavailable()));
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
            assert!(!failure_text("171", log).contains(&nvenc_unavailable()));
        }
        assert!(nvenc_cannot_encode().contains("too big"));
    }

    #[test]
    fn any_other_failure_is_the_exit_code_and_log_alone() {
        let log = "[vost#0:0/prores_aw @ 0] Error while opening encoder - maybe incorrect parameters such as bit_rate, rate, width or height.";
        assert_eq!(
            failure_text("1", log),
            crate::messages::render::ffmpeg_failed("1", log)
        );
    }
}
