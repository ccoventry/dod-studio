//! How many video frames a rendered file holds, read from its container's
//! own index rather than from FFmpeg's `-progress` output (#1451): FFmpeg
//! 6.1 and 7.0 print `frame=` only for filtered streams, so a stream-copy
//! join reports none there. A segmented render checks each segment and the
//! joined clip by it, and a finished recording's sound is added by a stream
//! copy too (#1863).

use std::path::Path;

/// The video frames in `file`, written as `file_ext`'s container (`.avi`,
/// else a MOV or MP4), or `None` when its header can't be read.
pub(super) fn count_frames(file: &Path, file_ext: &str) -> Option<usize> {
    if file_ext.eq_ignore_ascii_case(".avi") {
        return crate::hlcr::scanner::avi_video_frames(file);
    }
    crate::hlcr::scanner::mov_video_frames(file)
}
