//! Takes kept after their clip finished, as room a batch can still get
//! (#1489). With "Only when space is needed", a drive normally holds finished
//! takes, this batch's and older ones, and they go only when take clean-up is
//! asked. How long ago a take finished says nothing about that: a clip that
//! is short only while nobody asked must not count as one that can never fit.
//!
//! So a room check that finds a clip can't fit counts what clean-up would
//! delete there before it says so ([`count_kept`]). A take clean-up tried to
//! delete and couldn't stops counting [`FINISHED_GRACE`] after the first try.
//!
//! Finding those takes walks every Destinations folder, so one walk serves
//! every drive for [`LIST_AGAIN`], and it runs with the state unlocked.

use super::State;
use super::room_check::RoomDrive;
use lock_recover::lock_or_recover;
use native::hlcr::capture_room::{FINISHED_GRACE, PendingTake};
use native::hlcr::take_cleanup::folder_key;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long one walk's list of finished takes is used: what a hold waits
/// between two asks to clean-up (`watch::REASK_EVERY`).
const LIST_AGAIN: Duration = Duration::from_secs(10);

/// A finished take clean-up may delete when a job needs its room.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct KeptTake {
    pub folder: PathBuf,
    pub volume: String,
}

/// What a batch knows about the finished takes on its capture drives.
#[derive(Debug, Default)]
pub(super) struct KeptTakes {
    /// The last walk's list, and when it ended.
    listed: Option<(Instant, Arc<Vec<KeptTake>>)>,
    /// When clean-up first failed to delete a take, by `folder_key`.
    failed: HashMap<String, Instant>,
}

impl KeptTakes {
    /// Clean-up was asked for these takes' room and couldn't delete them.
    /// It tries again at each ask; the first time counts.
    pub(super) fn note_failed<'a>(&mut self, folders: impl IntoIterator<Item = &'a PathBuf>) {
        let now = Instant::now();
        for folder in folders {
            self.failed
                .entry(folder_key(&folder.to_string_lossy()))
                .or_insert(now);
        }
    }

    fn given_up_on(&self, folder: &Path) -> bool {
        self.failed
            .get(&folder_key(&folder.to_string_lossy()))
            .is_some_and(|at| at.elapsed() >= FINISHED_GRACE)
    }

    #[cfg(test)]
    pub(super) fn failed_ago(&mut self, folder: &str, ago: Duration) {
        let at = Instant::now().checked_sub(ago).expect("a clock that old");
        self.failed.insert(folder_key(folder), at);
    }
}

/// The finished takes on `volume` clean-up hasn't given up on, from the last
/// walk while it is fresh, else from a new one.
fn kept_on(state: &Mutex<State>, volume: &str, drive: &impl RoomDrive) -> Vec<KeptTake> {
    let fresh = lock_or_recover(state)
        .kept
        .listed
        .as_ref()
        .filter(|(at, _)| at.elapsed() < LIST_AGAIN)
        .map(|(_, takes)| Arc::clone(takes));
    let takes = fresh.unwrap_or_else(|| {
        let takes = Arc::new(drive.kept_takes());
        lock_or_recover(state).kept.listed = Some((Instant::now(), Arc::clone(&takes)));
        takes
    });
    let state = lock_or_recover(state);
    takes
        .iter()
        .filter(|t| t.volume == volume && !state.kept.given_up_on(&t.folder))
        .cloned()
        .collect()
}

/// `folder` is `block` or inside it, however the two are spelled.
fn is_under(folder: &Path, block: &Path) -> bool {
    let key = |p: &Path| PathBuf::from(folder_key(&p.to_string_lossy()));
    key(folder).starts_with(key(block))
}

/// A recorded take of this batch, by its block's folder, as the check that
/// couldn't fit the clip counted it.
pub(super) struct Counted {
    pub block: PathBuf,
    pub take: PendingTake,
}

/// Counts in `counted` what take clean-up would delete on `volume`: this
/// batch's takes it left out, and other takes there, sized one by one until
/// they add up to `wanted_bytes`. Only for a policy that deletes when space
/// is needed (`CleanupPolicy::makes_room`).
pub(super) fn count_kept(
    state: &Mutex<State>,
    volume: &str,
    wanted_bytes: u64,
    counted: &mut Vec<Counted>,
    drive: &impl RoomDrive,
) {
    let mut others = 0u64;
    for kept in kept_on(state, volume, drive) {
        let own = counted
            .iter()
            .position(|c| is_under(&kept.folder, &c.block));
        if own.is_some_and(|i| counted[i].take.render_coming) || others >= wanted_bytes {
            continue;
        }
        let Some(bytes) = drive.deletion_bytes(&kept.folder) else {
            continue;
        };
        match own {
            Some(i) => counted[i].take = PendingTake::kept(counted[i].take.raw_bytes),
            None => {
                others = others.saturating_add(bytes);
                counted.push(Counted {
                    block: kept.folder,
                    take: PendingTake::kept(bytes),
                });
            }
        }
    }
}

#[cfg(test)]
#[path = "capture_room_kept_tests.rs"]
mod tests;
