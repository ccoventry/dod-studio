//! Which of three things a job does with its take.

use super::super::config::RenderCodec;
use super::super::scanner::ClipData;

/// What a job does with its take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Work {
    /// Renders it to the job's codec.
    Encode,
    /// "Skip" on an OBS take: no FFmpeg involved at all, just a copy into the
    /// export pool with the pipeline's naming applied.
    CopyFile,
    /// Skip on a take whose picture was recorded finished (#1863,
    /// `added_sound`).
    AddSound,
}

impl Work {
    pub(super) fn of(clip: &ClipData, codec: RenderCodec) -> Self {
        match codec {
            RenderCodec::SourceCopy if clip.finished_picture => Self::AddSound,
            RenderCodec::SourceCopy => Self::CopyFile,
            _ => Self::Encode,
        }
    }
}
