//! The text a failed FFmpeg render shows: its exit code and log, led by a
//! plain line when the log says why in words a user can act on.

/// What FFmpeg's log says when an NVENC encoder cannot start on this PC: no
/// NVIDIA card or driver (`nvcuda.dll`, `CUDA_ERROR_NO_DEVICE`), or a card
/// without the codec (`No capable devices found`, `OpenEncodeSessionEx
/// failed`). FFmpeg's last lines then blame the bitrate or frame size
/// ("maybe incorrect parameters"), which points the wrong way (#1853).
const NVENC_UNAVAILABLE: &[&str] = &[
    "Cannot load nvcuda.dll",
    "CUDA_ERROR_NO_DEVICE",
    "No capable devices found",
    "OpenEncodeSessionEx failed",
    "Cannot load nvEncodeAPI",
];

/// A failed render's text: [`crate::messages::render::ffmpeg_failed`], led
/// by [`crate::messages::render::nvenc_unavailable`] when the log says an
/// NVENC encoder could not start. The choice stays offered: the line only
/// says what to pick instead.
pub(super) fn failure_text(exit_code: &str, log: &str) -> String {
    let failed = crate::messages::render::ffmpeg_failed(exit_code, log);
    if NVENC_UNAVAILABLE.iter().any(|sign| log.contains(sign)) {
        format!("{} {failed}", crate::messages::render::nvenc_unavailable())
    } else {
        failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FFmpeg 7.1.1's log for `hevc_nvenc` with no usable card
    /// (`CUDA_VISIBLE_DEVICES=99`, an RTX 3070 Ti hidden from it).
    const NO_DEVICE_LOG: &str = "[hevc_nvenc @ 000001] cuInit(0) failed -> CUDA_ERROR_NO_DEVICE: no CUDA-capable device is detected
[vost#0:0/hevc_nvenc @ 000002] Error while opening encoder - maybe incorrect parameters such as bit_rate, rate, width or height.
[out#0/mp4 @ 000003] Nothing was written into output file, because at least one of its streams received no packets.";

    #[test]
    fn an_nvenc_encoder_that_cannot_start_leads_with_what_to_pick() {
        for log in [
            NO_DEVICE_LOG,
            "[h264_nvenc @ 0] Cannot load nvcuda.dll",
            "[hevc_nvenc @ 0] No capable devices found",
            "[hevc_nvenc @ 0] OpenEncodeSessionEx failed: unsupported device (2): (no details)",
        ] {
            let text = failure_text("171", log);
            assert!(
                text.starts_with(&crate::messages::render::nvenc_unavailable()),
                "{text}"
            );
            assert!(text.contains("exit code: 171"), "{text}");
            assert!(text.contains(log), "{text}");
        }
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
