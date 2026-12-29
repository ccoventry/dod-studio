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
use std::time::{Duration, Instant};

use super::client::{ObsClient, ObsError, RECORD_SETTLE_TIMEOUT, Settled};
use super::drop_rate::normalised;
use super::session::orphan_videos;

/// How long a stop that did reach OBS gets to finish before a second one is
/// sent: a stop takes about a second and took 4.5 s with OBS's encoder far
/// behind (#2027), and OBS takes a second stop during the first as "drop what
/// isn't encoded yet", which would cut the clip's end off. When the first
/// never arrived, this is how much longer the file runs past its clip.
const FIRST_STOP_FINISHES_WITHIN: Duration = Duration::from_secs(6);

/// The file of a clip whose recording has ended.
#[derive(Debug)]
pub(super) struct StoppedClip {
    pub(super) file: PathBuf,
    /// How much later than the clip's end the stop was sent, for one that was
    /// sent again: the most the file runs on past its clip.
    pub(super) ran_on: Option<Duration>,
}

/// Ends the recording into `dest` over a new connection, and gives its file;
/// the first stop was sent at `asked`. `None` when OBS isn't recording this
/// clip any more; a recording of something else is left running.
pub(super) fn stop_again(
    client: &mut ObsClient,
    dest: &Path,
    asked: Instant,
) -> Result<Option<StoppedClip>, ObsError> {
    if !client.is_recording()? || !is_folder(&client.record_directory()?, dest) {
        return Ok(None);
    }
    // Not the batch's Cancel: a cancelled batch stops its recording too.
    let never = AtomicBool::new(false);
    let settled = client.wait_until_not_recording(&never, FIRST_STOP_FINISHES_WITHIN)?;
    let mut stopped = None;
    if settled == Settled::StillRecording {
        let ran_on = Some(asked.elapsed());
        match client.stop_record() {
            Ok(file) => {
                let file = PathBuf::from(file);
                stopped = Some(StoppedClip { file, ran_on });
            }
            // OBS refuses a stop once it takes the recording for over, while
            // the file is still being finished (#2027): the first did arrive.
            Err(refused @ ObsError::Request { .. }) => {
                let settled = client.wait_until_not_recording(&never, RECORD_SETTLE_TIMEOUT)?;
                if settled == Settled::StillRecording {
                    return Err(refused);
                }
            }
            Err(e) => return Err(e),
        }
    }
    let mut files = orphan_videos(dest);
    // A second file is from an OBS that closed mid-clip and was set to record
    // again: neither holds the whole clip.
    if files.len() > 1 {
        return Ok(None);
    }
    Ok(stopped.or_else(|| {
        let file = files.pop()?;
        Some(StoppedClip { file, ran_on: None })
    }))
}

/// Whether OBS's record directory is `dest`, in OBS's own spelling of it.
fn is_folder(directory: &str, dest: &Path) -> bool {
    normalised(directory) == normalised(&dest.to_string_lossy())
}

#[cfg(test)]
#[path = "stop_retry_tests.rs"]
mod tests;
