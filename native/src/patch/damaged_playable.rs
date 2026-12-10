//! Whether a demo damaged partway (#811, #15) can play up to its damage.
//!
//! The trim reads with the strict parser, which refuses a damaged demo. The
//! game still plays one up to its first gap, so it is read once more with the
//! analyzer's tolerant reader, which says where it breaks and how many
//! entities the part before that holds. That count is of the readable part
//! only, so it is used here and never kept (`entity_counts`): the demo is read
//! each time it is about to play. The engine may get further than our reader
//! does, where nothing was counted.

use std::path::Path;

use crate::messages::trimmed_copies as messages;
use crate::patch::entity_counts::FileId;
use crate::patch::entity_trim::TrimError;

/// `Ok` when `demo`, which the strict read refused as `strict`, is damaged and
/// its readable part is within `limit`: the original plays. `id` is its
/// identity before that first read; a file that isn't the same after this one
/// is still being written, not damaged. `progress` gets how far through it is
/// (0.0-1.0). Logs the demos it lets through.
pub fn check_playable_part(
    demo: &Path,
    id: Option<&FileId>,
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
    if id.is_none() || FileId::of(demo).as_ref() != id {
        return Err(TrimError::Unreadable(
            messages::CHANGED_WHILE_READ.to_string(),
        ));
    }
    let info = read.map_err(TrimError::Unreadable)?.demo_info;
    // No damage found, or nothing before it: the strict read's reason stands.
    let (Some(damage), Some(count @ 1..)) = (&info.damage, info.peak_packet_entities) else {
        return Err(strict);
    };
    if count > limit {
        return Err(TrimError::DamagedOver {
            peak: count,
            repairable: hl_demo_auditor::repair::is_repairable(&bytes),
        });
    }
    crate::log_markdown(&messages::damaged_demo_plays(
        demo.file_name().unwrap_or_default().to_string_lossy(),
        damage.read_up_to_text(),
        count,
        limit,
    ));
    Ok(())
}
