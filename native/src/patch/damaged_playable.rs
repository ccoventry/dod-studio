//! Whether a demo damaged partway (#811, #15) can play up to its damage.
//!
//! The trim reads with the strict parser, which refuses a damaged demo. The
//! game still plays one with a gap up to that gap, so it is read once more
//! with the analyzer's tolerant reader, which says where it breaks and how
//! many entities the part before that holds. That count is of the readable
//! part only, so it is used here and never kept (`entity_counts`): the demo is
//! read each time it is about to play. The engine may get further than our
//! reader does, where nothing was counted.
//!
//! A file cut off before its end has lost its directory (#1983): the batch's
//! `viewdemo` plays it up to the cut, and only the console's `playdemo`
//! refuses it. Studio offers to repair it before a batch starts; when the
//! user starts anyway, it is passed on as it is and the activity log says where
//! it is cut off. One with a gap before the cut is said to be damaged at the gap.
//!
//! A demo still being copied reads as damaged too, and is whole by the time
//! the game opens it, so a file that changed or that another program has open
//! for writing is refused (`settled_demo`).

use std::path::Path;

use crate::messages::trimmed_copies as messages;
use crate::patch::entity_counts::FileId;
use crate::patch::entity_trim::TrimError;
use crate::patch::settled_demo::check_settled;

/// `Ok` when `demo`, which the strict read refused as `strict`, is damaged and
/// its readable part is within `limit`: the original plays. `id` is its
/// identity before that first read.
/// `progress` gets how far through it is (0.0-1.0). Logs the demos it lets
/// through.
pub fn check_playable_part(
    demo: &Path,
    id: &FileId,
    limit: u32,
    strict: TrimError,
    progress: &mut dyn FnMut(f32),
) -> Result<(), TrimError> {
    let bytes = std::fs::read(demo)
        .map_err(|e| TrimError::Unreadable(format!("{}: {e}", demo.display())))?;
    let read = analysis::Analysis::try_from_bytes_decoding(
        &bytes,
        analysis::Sounds::Skip,
        |done, total| progress(done as f32 / total.max(1) as f32),
    );
    check_settled(demo, id).map_err(TrimError::NotSettled)?;
    let info = read.map_err(TrimError::Unreadable)?.demo_info;
    let name = demo.file_name().unwrap_or_default().to_string_lossy();
    crate::log_markdown(&passed_line(&name, &info, &bytes, limit, strict)?);
    Ok(())
}

/// The activity-log line for the demo in `bytes`, read tolerantly as `info`,
/// that the batch passes on as it is, or why it is refused (`strict`, the
/// strict read's error, when there is nothing to judge). A file cut off
/// before its end that passes is logged as one that plays up to the cut
/// (#1983): `viewdemo` plays it without its directory; only `playdemo`
/// refuses it.
fn passed_line(
    name: &str,
    info: &analysis::DemoInfo,
    bytes: &[u8],
    limit: u32,
    strict: TrimError,
) -> Result<String, TrimError> {
    let (read_up_to, count) = judge(info, bytes, limit).unwrap_or(Err(strict))?;
    Ok(match &info.damage {
        Some(damage) if damage.is_cut_off() => {
            messages::cut_off_demo_plays_to_cut(name, damage.read_up_to_clock())
        }
        _ => messages::damaged_demo_plays(name, read_up_to, count, limit),
    })
}

/// Whether the demo in `bytes`, read tolerantly as `info`, can play up to its
/// damage: where that is, in words, and the count before it. `None` when it isn't damaged or has nothing before its damage, so there is
/// nothing to judge.
fn judge(
    info: &analysis::DemoInfo,
    bytes: &[u8],
    limit: u32,
) -> Option<Result<(String, u32), TrimError>> {
    let damage = info.damage.as_ref()?;
    let count = info.peak_packet_entities.filter(|&count| count != 0)?;
    Some(if count > limit {
        Err(TrimError::DamagedOver {
            peak: count,
            repairable: hl_demo_auditor::repair::is_repairable(bytes),
        })
    } else {
        Ok((damage.read_up_to_text(), count))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(bytes: &[u8]) -> analysis::DemoInfo {
        analysis::Analysis::try_from_bytes_decoding(bytes, analysis::Sounds::Skip, |_, _| ())
            .unwrap()
            .demo_info
    }

    #[test]
    fn a_demo_that_is_not_damaged_is_not_judged() {
        let whole = crate::test_support::ci_fixture();
        assert_eq!(judge(&read(&whole), &whole, 256), None);
    }

    /// Cut off at half (#1983): the line the batch logs says it plays up to
    /// the cut, not that it plays as it is.
    #[test]
    fn a_cut_off_demos_line_says_it_plays_up_to_the_cut_not_as_it_is() {
        let whole = crate::test_support::ci_fixture();
        let cut = &whole[..whole.len() / 2];
        let line = passed_line(
            "cut.dem",
            &read(cut),
            cut,
            256,
            TrimError::Unreadable("strict".into()),
        )
        .expect("passed on as the user chose");
        assert_eq!(
            line,
            messages::cut_off_demo_plays_to_cut(
                "cut.dem",
                read(cut).damage.unwrap().read_up_to_clock()
            )
        );
        assert!(!line.contains("plays as it is"), "{line}");
    }

    /// A copy that stopped at full size (#2059), partway through a frame and
    /// right at a frame's end: the same line as the plain cut's.
    #[test]
    fn a_zero_padded_copys_line_is_the_cut_off_one() {
        let whole = crate::test_support::ci_fixture();
        let half = whole.len() / 2;
        let edge = analysis::repair::find_first_hole(&whole[..half])
            .expect("a cut")
            .byte_offset as usize;
        for stopped in [half, edge] {
            let mut padded = whole.to_vec();
            padded[stopped..].fill(0);
            let info = read(&padded);
            let strict = TrimError::Unreadable("strict".into());
            let line = passed_line("padded.dem", &info, &padded, 256, strict)
                .expect("passed on as the user chose");
            let cut = read(&whole[..stopped]).damage.expect("cut off");
            assert_eq!(
                line,
                messages::cut_off_demo_plays_to_cut("padded.dem", cut.read_up_to_clock())
            );
        }
    }

    /// A gap before the cut is where such a demo stops, and Repair brings back
    /// what follows it, so its line is the gap's.
    #[test]
    fn a_gap_in_a_file_also_cut_off_later_is_not_called_the_cut() {
        let whole = crate::test_support::ci_fixture();
        let cut = &whole[..whole.len() / 2];
        let mut info = read(cut);
        info.damage.as_mut().unwrap().reason = "message length too long: 70000".into();
        let line = passed_line(
            "gap.dem",
            &info,
            cut,
            256,
            TrimError::Unreadable("s".into()),
        )
        .expect("passed on as it is");
        assert!(line.contains("is damaged partway"), "{line}");
        assert!(!line.contains("cut off"), "{line}");
    }
}
