//! The one more try a clip's stop gets, over a new connection, when the one
//! Studio had dropped.
//!
//! The recording doesn't end with the connection, so there is mostly a whole
//! clip to be had. But Studio can't tell what it missed: the stop may never
//! have reached OBS, may have reached it with only the answer lost, or OBS
//! may have closed and been opened again. Only a recording OBS is still
//! making of this clip counts as whole: it ran past the clip's end, whatever
//! ends it. Any other ended Studio doesn't know when, so what it left is a
//! partial take (`ObsSession::end_block` salvages it).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::client::{ObsClient, ObsError, Settled};
use super::drop_rate::normalised;
use super::session::orphan_videos;

/// How long a stop that did reach OBS gets to finish before a second one is
/// sent: a stop takes about a second (`client::RECORD_STOP_TIMEOUT`), and OBS
/// takes a second stop during the first as "drop what isn't encoded yet",
/// which would cut the clip's end off. When the first never arrived, this is
/// how much longer the file runs past its clip.
const FIRST_STOP_FINISHES_WITHIN: Duration = Duration::from_secs(3);

/// Ends the recording into `dest` over a new connection, and gives its file.
/// `None` when OBS isn't recording this clip any more; a recording of
/// something else is left running.
pub(super) fn stop_again(client: &mut ObsClient, dest: &Path) -> Result<Option<PathBuf>, ObsError> {
    if !client.is_recording()? || !is_folder(&client.record_directory()?, dest) {
        return Ok(None);
    }
    // Not the batch's Cancel: a cancelled batch stops its recording too.
    let never = AtomicBool::new(false);
    let settled = client.wait_until_not_recording(&never, FIRST_STOP_FINISHES_WITHIN)?;
    let stopped = match settled {
        Settled::NotRecording { .. } => None,
        Settled::StillRecording => Some(PathBuf::from(client.stop_record()?)),
    };
    let mut files = orphan_videos(dest);
    // A second file is from an OBS that closed mid-clip and was set to record
    // again: neither holds the whole clip.
    if files.len() > 1 {
        return Ok(None);
    }
    Ok(stopped.or_else(|| files.pop()))
}

/// Whether OBS's record directory is `dest`, in OBS's own spelling of it.
fn is_folder(directory: &str, dest: &Path) -> bool {
    normalised(directory) == normalised(&dest.to_string_lossy())
}

#[cfg(test)]
#[path = "stop_retry_tests.rs"]
mod tests;
