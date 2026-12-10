//! Whether a demo damaged partway (#811, #15) can play up to its damage.
//!
//! The trim reads with the strict parser, which refuses a damaged demo. The
//! game still plays one up to its first gap, so it is read once more with the
//! analyzer's tolerant reader, which says where it breaks and how many
//! entities the part before that holds. That count is of the readable part
//! only, so it is used here and never kept (`entity_counts`): the demo is read
//! each time it is about to play. The engine may get further than our reader
//! does, where nothing was counted.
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
    let (read_up_to, count) = judge(&info, &bytes, limit).unwrap_or(Err(strict))?;
    crate::log_markdown(&messages::damaged_demo_plays(
        demo.file_name().unwrap_or_default().to_string_lossy(),
        read_up_to,
        count,
        limit,
    ));
    Ok(())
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
}
