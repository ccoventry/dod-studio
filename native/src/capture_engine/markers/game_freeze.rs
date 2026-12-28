//! The hook's word that the game has drawn no frame for a while, and that
//! frames came back (#2388), read off the events pipe.
//!
//! The hook's watchdog (`goldsrc-hooks/src/hang.rs`, `freeze_notice.rs`)
//! sends `[dod-studio] GAME_FROZEN`, a tab and the seconds without a frame
//! when it reports a hang, and `GAME_RESUMED` with the stall's whole length
//! if frames come back. Studio only warns: the batch waits, and the game is
//! never closed for it.

use std::time::Duration;

const FROZEN: &str = "GAME_FROZEN";
const RESUMED: &str = "GAME_RESUMED";

/// A freeze the hook reported, or its end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GameFreeze {
    /// No frame for this long: the game may be frozen.
    Frozen(Duration),
    /// Frames came back after a freeze that lasted this long.
    Resumed(Duration),
}

/// The freeze in `label` (the text after the tag), if it is one. A line
/// with no number, or one that is not a length of time, is not one.
pub(super) fn parse(label: &str) -> Option<GameFreeze> {
    let (head, seconds) = label.split_once('\t')?;
    let make = match head.trim() {
        FROZEN => GameFreeze::Frozen,
        RESUMED => GameFreeze::Resumed,
        _ => return None,
    };
    let seconds: f32 = seconds.trim().parse().ok()?;
    Duration::try_from_secs_f32(seconds).ok().map(make)
}

impl GameFreeze {
    /// The activity log's line for it.
    pub(super) fn log_line(&self) -> String {
        match self {
            Self::Frozen(stalled) => crate::messages::game_freeze::frozen(*stalled),
            Self::Resumed(stalled) => crate::messages::game_freeze::resumed(*stalled),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_freeze_and_its_end_carry_their_seconds() {
        assert_eq!(
            parse("GAME_FROZEN\t20.3"),
            Some(GameFreeze::Frozen(Duration::from_secs_f32(20.3)))
        );
        assert_eq!(
            parse("GAME_RESUMED\t41.0"),
            Some(GameFreeze::Resumed(Duration::from_secs(41)))
        );
    }

    /// A wire value that is no length of time is dropped, never a panic
    /// (`Duration::from_secs_f32` panics on these, #655).
    #[test]
    fn a_bad_number_is_not_a_freeze() {
        assert_eq!(parse("GAME_FROZEN\t-1"), None);
        assert_eq!(parse("GAME_FROZEN\tNaN"), None);
        assert_eq!(parse("GAME_FROZEN\tsoon"), None);
        assert_eq!(parse("GAME_FROZEN"), None);
    }

    #[test]
    fn other_labels_are_not_freezes() {
        assert_eq!(parse("BATCH_HELD"), None);
        assert_eq!(parse("GAME_FROZEN_AGAIN\t20"), None);
        assert_eq!(parse("CLIP_SUMMARY\tclip=1"), None);
    }

    /// The hook builds only for i686 and cannot call this parser, so the
    /// test reads the hook's source for the two words; a rename there must
    /// break this test rather than the warning.
    #[test]
    fn the_hooks_labels_are_the_ones_parsed() {
        let source = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../goldsrc-hooks/src/hang/freeze_notice.rs"),
        )
        .expect("the hook's freeze_notice.rs");
        for (name, word) in [("FROZEN", FROZEN), ("RESUMED", RESUMED)] {
            assert!(
                source.contains(&format!("const {name}: &str = \"{word}\";")),
                "freeze_notice.rs no longer sends {word}: update parse() and this test together"
            );
        }
        assert!(
            source.contains("format!(\"{head}\\t{:.1}\", stalled.as_secs_f32())"),
            "freeze_notice.rs's label is no longer `<word>\\t<seconds>`"
        );
    }
}
