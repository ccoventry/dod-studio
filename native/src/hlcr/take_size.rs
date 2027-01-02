//! Whether a take's picture has the size its batch asked for. The game draws
//! 640x480 when it doesn't know the size it was started with, and says
//! nothing (`docs/goldsrc_dod_quirks.md`), so only the take shows it.

use std::path::Path;

use super::take_length::take_folders;
use super::take_settings::CaptureSettings;
use crate::patch::CaptureMode;

/// A take captured at another size than the batch asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WrongSize {
    pub asked: (u32, u32),
    pub got: (u32, u32),
}

/// The take under `block_folder` (or the take folder itself) against the size
/// in `settings`. `None` when they match or either is unknown: only a frame
/// sequence and a direct-to-video take hold the game's own picture. OBS scales
/// its recording to the size asked for, and an AGR take has no picture.
pub fn wrong_size(block_folder: &Path, settings: Option<&CaptureSettings>) -> Option<WrongSize> {
    let settings = settings?;
    let game_picture = [CaptureMode::FrameSequence, CaptureMode::DirectToVideo]
        .iter()
        .any(|mode| mode.to_str_id() == settings.mode);
    let asked = (
        u32::try_from(settings.width).ok()?,
        u32::try_from(settings.height).ok()?,
    );
    if !game_picture || asked.0 == 0 || asked.1 == 0 {
        return None;
    }
    let got = take_folders(block_folder)
        .iter()
        .find_map(|folder| super::scanner::take_picture_size(folder))?;
    // A codec may round an odd side to an even one: that is the size asked for.
    let same = got.0.abs_diff(asked.0) <= asked.0 % 2 && got.1.abs_diff(asked.1) <= asked.1 % 2;
    (!same).then_some(WrongSize { asked, got })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn settings(mode: &str, width: i32, height: i32) -> CaptureSettings {
        CaptureSettings {
            mode: mode.into(),
            width,
            height,
            ..CaptureSettings::default()
        }
    }

    /// A frame sequence's first frame, as far as its size.
    fn bmp(width: i32, height: i32) -> Vec<u8> {
        let mut frame = vec![0u8; 54];
        frame[18..22].copy_from_slice(&width.to_le_bytes());
        frame[22..26].copy_from_slice(&height.to_le_bytes());
        frame
    }

    /// A block folder whose take was captured at `width` x `height`.
    fn block(name: &str, width: i32, height: i32) -> Scratch {
        let scratch = Scratch::new(name);
        let all = scratch.path().join("take0000").join("all");
        std::fs::create_dir_all(&all).unwrap();
        std::fs::write(all.join("00000.bmp"), bmp(width, height)).unwrap();
        scratch
    }

    #[test]
    fn a_take_at_the_games_fallback_size_is_named() {
        let block = block("take_size_wrong", 640, 480);
        for mode in ["frame_sequence", "direct_to_video"] {
            assert_eq!(
                wrong_size(block.path(), Some(&settings(mode, 854, 480))),
                Some(WrongSize {
                    asked: (854, 480),
                    got: (640, 480)
                }),
                "{mode}"
            );
        }
    }

    #[test]
    fn the_size_asked_for_is_right_and_an_odd_side_may_be_rounded() {
        let whole = block("take_size_right", 1280, 720);
        let sized = |w, h| Some(settings("frame_sequence", w, h));
        assert_eq!(wrong_size(whole.path(), sized(1280, 720).as_ref()), None);
        let rounded = block("take_size_rounded", 1364, 768);
        assert_eq!(wrong_size(rounded.path(), sized(1365, 768).as_ref()), None);
        // An even side has nothing to round.
        assert!(wrong_size(rounded.path(), sized(1366, 768).as_ref()).is_some());
    }

    /// A direct-to-video take's header, as far as its picture size.
    fn avi(width: u32, height: i32) -> Vec<u8> {
        fn chunk(id: &[u8], body: &[u8]) -> Vec<u8> {
            let size = (body.len() as u32).to_le_bytes();
            [id, &size, body].concat()
        }
        let mut strh = vec![0u8; 56];
        strh[..4].copy_from_slice(b"vids");
        let mut strf = vec![0u8; 40];
        strf[4..8].copy_from_slice(&width.to_le_bytes());
        strf[8..12].copy_from_slice(&height.to_le_bytes());
        let strl = [&b"strl"[..], &chunk(b"strh", &strh), &chunk(b"strf", &strf)].concat();
        let hdrl = [&b"hdrl"[..], &chunk(b"LIST", &strl)].concat();
        chunk(b"RIFF", &[&b"AVI "[..], &chunk(b"LIST", &hdrl)].concat())
    }

    #[test]
    fn a_videos_size_is_read_from_its_header_once_it_is_there() {
        let scratch = Scratch::new("take_size_avi");
        let all = scratch.path().join("take0000").join("all");
        std::fs::create_dir_all(&all).unwrap();
        let asked = settings("direct_to_video", 854, 480);
        let judged = |header: &[u8]| {
            std::fs::write(all.join("video.avi"), header).unwrap();
            wrong_size(scratch.path(), Some(&asked)).map(|s| s.got)
        };
        assert_eq!(judged(&avi(640, 480)), Some((640, 480)));
        assert_eq!(judged(&avi(854, -480)), None);
        // Not written yet, cut before the size, or a damaged one.
        assert_eq!(judged(b""), None);
        assert_eq!(judged(&avi(640, 480)[..60]), None);
        assert_eq!(judged(&avi(640, 0)), None);
    }

    /// An unknown size on either side never reads as a wrong one.
    #[test]
    fn a_take_that_cannot_be_judged_is_left_alone() {
        let small = block("take_size_unjudged", 640, 480);
        for mode in ["obs", "agr"] {
            assert_eq!(
                wrong_size(small.path(), Some(&settings(mode, 1280, 720))),
                None,
                "{mode}"
            );
        }
        assert_eq!(wrong_size(small.path(), None), None);
        let unset = settings("frame_sequence", 0, 0);
        assert_eq!(wrong_size(small.path(), Some(&unset)), None);
        let empty = Scratch::new("take_size_empty");
        let asked = settings("frame_sequence", 1280, 720);
        assert_eq!(wrong_size(empty.path(), Some(&asked)), None);
    }
}
