//! Whether a running batch's clip can still reach its capture drive, and
//! the wake-up of the worker that watches it until the clip starts (#2014).
//!
//! A drive is "there" for a clip only when the clip's take would land on
//! it: its root, or the folder a disk is mounted at, reads (a disk mounted
//! in a folder that went leaves the folder naming it), it is the same
//! volume the clip was given (a different stick that took the letter is
//! not), and the clip's folder link, when it has one, still leads to a
//! folder. Free space it can't read does not count against it: a
//! network share or a `subst` letter has none and is there all the same.

use super::lines::drive_label;
use native::hlcr::take_cleanup::volume_of;
use std::path::Path;
use std::sync::{Condvar, MutexGuard, PoisonError};
use std::time::Duration;

/// The capture drive of a clip whose take goes to `folder` is there:
/// `folder`'s drive is (`disk::drive_is_there`: its root reads, and so does
/// the folder a disk is mounted at, which still names a disk that went),
/// its volume (`volume_of`) is still
/// `volume`, the one it had when the batch started, and `link`, the clip's
/// folder link beside the game, leads to a folder when it exists. A link
/// that was never made leaves the take where it is; one whose target went
/// would write into nothing.
pub(super) fn clip_drive_there(folder: &Path, volume: &str, link: Option<&Path>) -> bool {
    native::sys::disk::drive_is_there(folder)
        && volume_of(folder) == volume
        && link.is_none_or(|link| link.symlink_metadata().is_err() || link.is_dir())
}

/// What a line calls the drive a take in `folder` lands on, for one that
/// says it is gone: the folder its volume is mounted at (`H:`, or
/// `D:\Captures` for a disk mounted in a folder), past a junction (#2056),
/// so it names the drive to plug back in and not the one holding the link.
/// `folder`'s own drive when Windows can't place it (a share). Read as the
/// batch starts, while the drive is there: a junction to a drive that went
/// leads nowhere, so its name can't be read any more.
pub(super) fn drive_name(folder: &Path) -> String {
    native::sys::disk::landing_mount(folder)
        .map_or_else(|| drive_label(folder), |mount| mount_name(&mount))
}

/// A mount folder as a line names it: `H:` for `H:\`.
fn mount_name(mount: &Path) -> String {
    let mount = mount.display().to_string();
    mount.trim_end_matches(['\\', '/']).to_string()
}

/// Wakes the room-check worker watching a clip's drive
/// (`StartEnv::wait_for_drive_look`) when a clip starts or the batch ends,
/// so it takes the next check at once rather than at its next look.
#[derive(Debug, Default)]
pub(super) struct ClipBegan(Condvar);

impl ClipBegan {
    /// Waits on `guard`'s mutex for up to `longest`, or not at all when
    /// `done` already holds for what it guards: a wake sent before this
    /// call changed that state under the same lock, so none is lost.
    pub(super) fn wait<T>(
        &self,
        guard: MutexGuard<'_, T>,
        done: impl Fn(&T) -> bool,
        longest: Duration,
    ) {
        if done(&guard) {
            return;
        }
        // A poisoned lock is recovered as everywhere else (`lock_or_recover`);
        // the guard handed back is dropped either way.
        let _ = self
            .0
            .wait_timeout(guard, longest)
            .map_err(PoisonError::into_inner);
    }

    /// Wakes every waiter. Call it after changing the state they wait on,
    /// with its lock released.
    pub(super) fn wake(&self) {
        self.0.notify_all();
    }
}

#[cfg(test)]
#[path = "capture_room_drive_tests.rs"]
mod tests;
